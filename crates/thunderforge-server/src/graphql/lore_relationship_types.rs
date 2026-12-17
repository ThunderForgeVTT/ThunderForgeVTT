//! Spec 113 US3 (research R6): the kinds of relationship a world's lore
//! may state. Built-in types are constants every world has; whoever runs
//! the world adds its own, each with a wording for each direction or one
//! wording read both ways (FR-035 to FR-039).

use async_graphql::{
    Context, Error, ErrorExtensions, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::{DateTime, Utc};
use thunderforge_core::lore_relationships::{
    BUILTIN_RELATIONSHIP_TYPES, BuiltinRelationshipType, builtin_relationship_type,
};
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::graphql::app_state;
use crate::lore_events::{LoreChange, announce_lore_changed_pg};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

pub const MAX_WORDING_CHARS: usize = 60;

/// A relationship type as a reader sees it.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct LoreRelationshipType {
    /// A built-in key in lower case, or a world type's id.
    pub key: String,
    pub forward: String,
    pub reverse: Option<String>,
    pub both_ways: bool,
    pub built_in: bool,
    pub retired: bool,
}

impl From<&BuiltinRelationshipType> for LoreRelationshipType {
    fn from(t: &BuiltinRelationshipType) -> Self {
        Self {
            key: t.key.to_owned(),
            forward: t.forward.to_owned(),
            reverse: t.reverse.map(str::to_owned),
            both_ways: t.both_ways(),
            built_in: true,
            retired: false,
        }
    }
}

/// A world's own type, as stored.
#[derive(Debug, Clone)]
pub struct WorldTypeRow {
    pub id: Uuid,
    pub world_id: Uuid,
    pub forward: String,
    pub reverse: Option<String>,
    pub both_ways: bool,
    pub retired_at: Option<DateTime<Utc>>,
}

impl From<&WorldTypeRow> for LoreRelationshipType {
    fn from(t: &WorldTypeRow) -> Self {
        Self {
            key: t.id.to_string(),
            forward: t.forward.clone(),
            reverse: t.reverse.clone(),
            both_ways: t.both_ways,
            built_in: false,
            retired: t.retired_at.is_some(),
        }
    }
}

/// A type named by a write: a built-in key or one of the world's own.
#[derive(Debug, Clone)]
pub enum TypeRef {
    Builtin(&'static BuiltinRelationshipType),
    World(WorldTypeRow),
}

impl TypeRef {
    pub fn both_ways(&self) -> bool {
        match self {
            TypeRef::Builtin(t) => t.both_ways(),
            TypeRef::World(t) => t.both_ways,
        }
    }
    pub fn builtin_key(&self) -> Option<&'static str> {
        match self {
            TypeRef::Builtin(t) => Some(t.key),
            TypeRef::World(_) => None,
        }
    }
    pub fn world_type_id(&self) -> Option<Uuid> {
        match self {
            TypeRef::Builtin(_) => None,
            TypeRef::World(t) => Some(t.id),
        }
    }
    pub fn retired(&self) -> bool {
        matches!(self, TypeRef::World(t) if t.retired_at.is_some())
    }
}

pub(crate) fn plain(message: impl Into<String>) -> Error {
    Error::new(message.into()).extend_with(|_, ext| ext.set("code", "BAD_REQUEST"))
}

pub(crate) fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

fn forbidden() -> Error {
    Error::new("Only whoever runs the world changes this")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

fn type_not_found() -> Error {
    Error::new("relationship type not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

/// Every one of the world's own types, retired ones too.
pub async fn world_types_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Vec<WorldTypeRow>, sqlx::Error> {
    sqlx::query_as!(
        WorldTypeRow,
        "SELECT id, world_id, forward, reverse, both_ways, retired_at
         FROM world_lore_relationship_types WHERE world_id = $1
         ORDER BY lower(forward), id",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
}

async fn world_type_pg(
    conn: &mut sqlx::PgConnection,
    type_id: Uuid,
) -> Result<Option<WorldTypeRow>, sqlx::Error> {
    sqlx::query_as!(
        WorldTypeRow,
        "SELECT id, world_id, forward, reverse, both_ways, retired_at
         FROM world_lore_relationship_types WHERE id = $1",
        type_id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The type `key` names in `world_id`: a built-in key, or a world type's id
/// in that world.
pub async fn resolve_type_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    key: &str,
) -> GraphQLResult<TypeRef> {
    let key = key.trim();
    if let Some(builtin) = builtin_relationship_type(&key.to_lowercase()) {
        return Ok(TypeRef::Builtin(builtin));
    }
    let id =
        Uuid::parse_str(key).map_err(|_| plain(format!("\"{key}\" is not a relationship type")))?;
    world_type_pg(conn, id)
        .await
        .map_err(database)?
        .filter(|t| t.world_id == world_id)
        .map(TypeRef::World)
        .ok_or_else(type_not_found)
}

/// A wording as stored: outer space trimmed, inner runs of space made one.
pub fn normalise_wording(raw: &str) -> GraphQLResult<String> {
    let wording = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if wording.is_empty() || wording.chars().count() > MAX_WORDING_CHARS {
        return Err(plain(format!(
            "a wording needs at least one character and at most {MAX_WORDING_CHARS}"
        )));
    }
    Ok(wording)
}

/// Refuses `wordings` that another type in the world already uses, in
/// either direction, case ignored (FR-036). `except` is the type being
/// renamed.
pub fn check_wordings_free(
    wordings: &[&str],
    world_types: &[WorldTypeRow],
    except: Option<Uuid>,
) -> GraphQLResult<()> {
    if let [a, b] = wordings
        && a.to_lowercase() == b.to_lowercase()
    {
        return Err(plain(
            "the two wordings must differ; make it a both-ways type instead",
        ));
    }
    for wording in wordings {
        let wanted = wording.to_lowercase();
        let builtin = BUILTIN_RELATIONSHIP_TYPES
            .iter()
            .any(|t| t.forward == wanted || t.reverse.is_some_and(|r| r == wanted));
        let world = world_types.iter().any(|t| {
            Some(t.id) != except
                && (t.forward.to_lowercase() == wanted
                    || t.reverse
                        .as_deref()
                        .is_some_and(|r| r.to_lowercase() == wanted))
        });
        if builtin || world {
            return Err(plain(format!(
                "\"{wording}\" is already a relationship type in this world"
            )));
        }
    }
    Ok(())
}

async fn uses_pg(conn: &mut sqlx::PgConnection, type_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM world_lore_relationships WHERE custom_type_id = $1"#,
        type_id
    )
    .fetch_one(&mut *conn)
    .await
}

/// The types a reader may see (FR-039): every type for whoever runs the
/// world; for anyone else the built-in ones and the world's own that a
/// relationship they may see uses.
pub async fn world_lore_relationship_types_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    include_retired: bool,
) -> GraphQLResult<Vec<LoreRelationshipType>> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    crate::auth::world_membership::require_world_member_pg(&mut conn, viewer.user_id, world_id)
        .await
        .map_err(|_| Error::new("world not found"))?;
    let runs = viewer.runs_world_pg(&mut conn, world_id).await;
    let mut types: Vec<LoreRelationshipType> = BUILTIN_RELATIONSHIP_TYPES
        .iter()
        .map(LoreRelationshipType::from)
        .collect();
    let own = world_types_pg(&mut conn, world_id)
        .await
        .map_err(database)?;
    drop(conn);
    let seen: Option<std::collections::HashSet<Uuid>> = if runs {
        None
    } else {
        Some(
            crate::graphql::lore_relationships::visible_relationships(
                state, viewer, world_id, None,
            )
            .await?
            .into_iter()
            .filter_map(|r| r.row.custom_type_id)
            .collect(),
        )
    };
    types.extend(
        own.iter()
            .filter(|t| include_retired || t.retired_at.is_none())
            .filter(|t| seen.as_ref().is_none_or(|s| s.contains(&t.id)))
            .map(LoreRelationshipType::from),
    );
    Ok(types)
}

async fn runs_and_unpaused(
    conn: &mut sqlx::PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
) -> GraphQLResult<()> {
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(forbidden());
    }
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)
}

/// Testable core of `createLoreRelationshipType` (FR-035, FR-036).
pub async fn create_lore_relationship_type_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    forward: &str,
    reverse: Option<&str>,
    both_ways: bool,
) -> GraphQLResult<LoreRelationshipType> {
    let forward = normalise_wording(forward)?;
    let reverse = match (both_ways, reverse) {
        (true, _) => None,
        (false, Some(r)) => Some(normalise_wording(r)?),
        (false, None) => {
            return Err(plain(
                "a type read differently each way needs a wording for each direction",
            ));
        }
    };
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    runs_and_unpaused(&mut conn, &viewer, world_id).await?;
    let own = world_types_pg(&mut conn, world_id)
        .await
        .map_err(database)?;
    let mut wordings = vec![forward.as_str()];
    wordings.extend(reverse.as_deref());
    check_wordings_free(&wordings, &own, None)?;
    let row = sqlx::query_as!(
        WorldTypeRow,
        "INSERT INTO world_lore_relationship_types
             (id, world_id, forward, reverse, both_ways, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $6)
         RETURNING id, world_id, forward, reverse, both_ways, retired_at",
        Uuid::now_v7(),
        world_id,
        forward,
        reverse,
        both_ways,
        viewer.user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => plain(format!(
            "\"{forward}\" is already a relationship type in this world"
        )),
        e => database(e),
    })?;
    announce_lore_changed_pg(
        &mut conn,
        world_id,
        LoreChange::World { gm_only: false },
        viewer.user_id,
    )
    .await;
    Ok(LoreRelationshipType::from(&row))
}

/// The world type `type_id`, for whoever runs its world, the world unpaused.
async fn own_type(
    conn: &mut sqlx::PgConnection,
    viewer: &Viewer,
    type_id: Uuid,
) -> GraphQLResult<WorldTypeRow> {
    let row = world_type_pg(conn, type_id)
        .await
        .map_err(database)?
        .ok_or_else(type_not_found)?;
    if !viewer.runs_world_pg(conn, row.world_id).await {
        return Err(type_not_found());
    }
    refuse_if_paused_pg(conn, row.world_id)
        .await
        .map_err(Error::from)?;
    Ok(row)
}

/// Testable core of `updateLoreRelationshipType` (FR-037): new wording
/// everywhere at once; the both-ways flag only while unused.
pub async fn update_lore_relationship_type_impl(
    state: &AppState,
    viewer: Viewer,
    type_id: Uuid,
    forward: Option<&str>,
    reverse: Option<&str>,
    both_ways: Option<bool>,
) -> GraphQLResult<LoreRelationshipType> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let row = own_type(&mut conn, &viewer, type_id).await?;
    let both_ways_now = both_ways.unwrap_or(row.both_ways);
    if both_ways_now != row.both_ways {
        let used = uses_pg(&mut conn, type_id).await.map_err(database)?;
        if used > 0 {
            return Err(plain(format!(
                "that type is still used by {used} relationships"
            )));
        }
    }
    let forward = match forward {
        Some(f) => normalise_wording(f)?,
        None => row.forward.clone(),
    };
    let reverse = if both_ways_now {
        None
    } else {
        match reverse.map(normalise_wording).transpose()? {
            Some(r) => Some(r),
            None => Some(row.reverse.clone().ok_or_else(|| {
                plain("a type read differently each way needs a wording for each direction")
            })?),
        }
    };
    let own = world_types_pg(&mut conn, row.world_id)
        .await
        .map_err(database)?;
    let mut wordings = vec![forward.as_str()];
    wordings.extend(reverse.as_deref());
    check_wordings_free(&wordings, &own, Some(type_id))?;
    let updated = sqlx::query_as!(
        WorldTypeRow,
        "UPDATE world_lore_relationship_types
         SET forward = $2, reverse = $3, both_ways = $4, updated_by = $5, updated_at = now()
         WHERE id = $1
         RETURNING id, world_id, forward, reverse, both_ways, retired_at",
        type_id,
        forward,
        reverse,
        both_ways_now,
        viewer.user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => plain(format!(
            "\"{forward}\" is already a relationship type in this world"
        )),
        e => database(e),
    })?;
    announce_lore_changed_pg(
        &mut conn,
        row.world_id,
        LoreChange::World { gm_only: false },
        viewer.user_id,
    )
    .await;
    Ok(LoreRelationshipType::from(&updated))
}

/// Testable core of `retireLoreRelationshipType` (FR-038): retired, it
/// leaves the pickers and takes no new relationships; its own stay.
pub async fn retire_lore_relationship_type_impl(
    state: &AppState,
    viewer: Viewer,
    type_id: Uuid,
    retired: bool,
) -> GraphQLResult<LoreRelationshipType> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let row = own_type(&mut conn, &viewer, type_id).await?;
    let updated = sqlx::query_as!(
        WorldTypeRow,
        "UPDATE world_lore_relationship_types
         SET retired_at = CASE WHEN $2 THEN COALESCE(retired_at, now()) ELSE NULL END,
             updated_by = $3, updated_at = now()
         WHERE id = $1
         RETURNING id, world_id, forward, reverse, both_ways, retired_at",
        type_id,
        retired,
        viewer.user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(database)?;
    announce_lore_changed_pg(
        &mut conn,
        row.world_id,
        LoreChange::World { gm_only: false },
        viewer.user_id,
    )
    .await;
    Ok(LoreRelationshipType::from(&updated))
}

/// Testable core of `deleteLoreRelationshipType` (FR-039): only unused.
pub async fn delete_lore_relationship_type_impl(
    state: &AppState,
    viewer: Viewer,
    type_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let row = own_type(&mut conn, &viewer, type_id).await?;
    let used = uses_pg(&mut conn, type_id).await.map_err(database)?;
    if used > 0 {
        return Err(plain(format!(
            "that type is still used by {used} relationships"
        )));
    }
    let gone = sqlx::query!(
        "DELETE FROM world_lore_relationship_types WHERE id = $1",
        type_id
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?
    .rows_affected();
    announce_lore_changed_pg(
        &mut conn,
        row.world_id,
        LoreChange::World { gm_only: false },
        viewer.user_id,
    )
    .await;
    Ok(gone > 0)
}

#[derive(Default)]
pub struct LoreRelationshipTypesQuery;

#[Object]
impl LoreRelationshipTypesQuery {
    /// The relationship types this world offers: built-in ones, then its
    /// own. Retired ones only when asked for.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_lore_relationship_types(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        #[graphql(default = false)] include_retired: bool,
    ) -> GraphQLResult<Vec<LoreRelationshipType>> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        world_lore_relationship_types_impl(app_state(ctx)?, viewer, world_id, include_retired).await
    }
}

async fn viewer_for_type(ctx: &Context<'_>, type_id: Uuid) -> GraphQLResult<Viewer> {
    let state = app_state(ctx)?;
    let world_id = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        world_type_pg(&mut conn, type_id)
            .await
            .map_err(database)?
            .ok_or_else(type_not_found)?
            .world_id
    };
    crate::auth::viewer::viewer_for(ctx, world_id).await
}

#[derive(Default)]
pub struct LoreRelationshipTypesMutation;

#[Object]
impl LoreRelationshipTypesMutation {
    /// Add a relationship type to the world: a wording for each direction,
    /// or one read both ways. Whoever runs the world.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn create_lore_relationship_type(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        forward: String,
        reverse: Option<String>,
        both_ways: bool,
    ) -> GraphQLResult<LoreRelationshipType> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        create_lore_relationship_type_impl(
            app_state(ctx)?,
            viewer,
            world_id,
            &forward,
            reverse.as_deref(),
            both_ways,
        )
        .await
    }

    /// Rename a world type, or change whether it reads both ways (only
    /// while no relationship uses it).
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn update_lore_relationship_type(
        &self,
        ctx: &Context<'_>,
        type_id: Uuid,
        forward: Option<String>,
        reverse: Option<String>,
        both_ways: Option<bool>,
    ) -> GraphQLResult<LoreRelationshipType> {
        let viewer = viewer_for_type(ctx, type_id).await?;
        update_lore_relationship_type_impl(
            app_state(ctx)?,
            viewer,
            type_id,
            forward.as_deref(),
            reverse.as_deref(),
            both_ways,
        )
        .await
    }

    /// Retire a world type (no new relationships of it), or restore it.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn retire_lore_relationship_type(
        &self,
        ctx: &Context<'_>,
        type_id: Uuid,
        retired: bool,
    ) -> GraphQLResult<LoreRelationshipType> {
        let viewer = viewer_for_type(ctx, type_id).await?;
        retire_lore_relationship_type_impl(app_state(ctx)?, viewer, type_id, retired).await
    }

    /// Delete a world type no relationship uses.
    #[graphql(directive = mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_lore_relationship_type(
        &self,
        ctx: &Context<'_>,
        type_id: Uuid,
    ) -> GraphQLResult<bool> {
        let viewer = viewer_for_type(ctx, type_id).await?;
        delete_lore_relationship_type_impl(app_state(ctx)?, viewer, type_id).await
    }
}
