//! Spec 026: authoring a collection — create, rename, delete, add and remove
//! members. Sharing and copying live in `mutations_collection_shares.rs`.
//!
//! Governed by ADR-069 (the DMCA determination) and ADR-070 (the anonymous
//! read path). Two of ADR-069's conditions live in this file and must stay
//! true:
//!
//! * **No enumeration.** `world_collections(worldId)` returns one world's
//!   collections to a caller with authority over that world, and there is
//!   deliberately no query that reaches further. Adding one re-opens the
//!   determination.
//! * **Nothing restricted enters a collection** (FR-001a), because a
//!   collection is read by anyone holding its link — signed out, under
//!   ADR-070 — and publishing restricted content is the one failure in this
//!   feature its owner cannot undo.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult, SimpleObject};
use uuid::Uuid;

use crate::auth::world_membership::is_dm_of_world;
use crate::collections::{MAX_MEMBERS, is_known_member_type, membership};
use crate::compendium::origin::{ContentOrigin, LeaveRefusal, refusal_from_database_pg};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::{Collection, CollectionMember};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct CreateCollectionInput {
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct UpdateCollectionInput {
    pub collection_id: Uuid,
    pub name: Option<String>,
    pub description: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct AddCollectionMemberInput {
    pub collection_id: Uuid,
    pub member_type: String,
    pub member_id: Uuid,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLCollection {
    pub id: Uuid,
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub member_count: i32,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLCollectionMember {
    pub id: Uuid,
    pub collection_id: Uuid,
    pub member_type: String,
    pub member_id: Uuid,
    pub sort_order: i32,
}

impl From<CollectionMember> for GraphQLCollectionMember {
    fn from(row: CollectionMember) -> Self {
        Self {
            id: row.id,
            collection_id: row.collection_id,
            member_type: row.member_type,
            member_id: row.member_id,
            sort_order: row.sort_order,
        }
    }
}

/// The collection's world, and an authority check over it in one step.
///
/// Every mutation here funnels through this rather than checking authority
/// each in its own way. A second way to answer "may this caller touch this
/// collection" is a second place for the answer to drift.
async fn require_collection_authority(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    collection_id: Uuid,
) -> GraphQLResult<Uuid> {
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_collections WHERE id = $1 LIMIT 1",
        collection_id,
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load collection"))?
    // "Not found" rather than "not permitted": a caller with no authority over
    // the world must not learn that a collection with this id exists.
    .ok_or_else(|| Error::new("Collection not found"))?;

    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Collection not found"));
    }

    Ok(world_id)
}

/// Testable core of `createCollection` (FR-001).
pub async fn create_collection_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: CreateCollectionInput,
) -> GraphQLResult<Collection> {
    if !is_dm_of_world(state, user_id, is_admin, input.world_id).await? {
        return Err(Error::new(
            "You must be the DM (Owner or GM) of this world to create a collection in it",
        ));
    }

    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(Error::new("A collection needs a name"));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, input.world_id).await?;

    sqlx::query_as!(
        Collection,
        "INSERT INTO world_collections (id, world_id, name, description, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $5)
         RETURNING id, world_id, name, description, created_by, updated_by, created_at,
                   updated_at",
        Uuid::now_v7(),
        input.world_id,
        name,
        input.description,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to create collection: {e}")))
}

/// Testable core of `updateCollection` (FR-005).
pub async fn update_collection_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: UpdateCollectionInput,
) -> GraphQLResult<Collection> {
    let world_id =
        require_collection_authority(state, user_id, is_admin, input.collection_id).await?;

    if let Some(name) = &input.name
        && name.trim().is_empty()
    {
        return Err(Error::new("A collection needs a name"));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    // A field left out keeps its value: COALESCE per optional field, as the
    // Diesel changeset skipped a `None`.
    sqlx::query_as!(
        Collection,
        "UPDATE world_collections
         SET name = COALESCE($1, name), description = COALESCE($2, description),
             updated_by = $3, updated_at = $4
         WHERE id = $5
         RETURNING id, world_id, name, description, created_by, updated_by, created_at,
                   updated_at",
        input.name.map(|n| n.trim().to_string()),
        input.description,
        user_id,
        chrono::Utc::now().naive_utc(),
        input.collection_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to update collection: {e}")))
}

/// Testable core of `deleteCollection` (US2 scenario 4).
///
/// Deletes the collection, its membership rows and its share rows — and **no
/// artifacts** (FR-004). The share row going with it is what makes the link
/// stop resolving; FR-009d requires that to be indistinguishable from a code
/// that never existed, which it is, because there is nothing left to find.
pub async fn delete_collection_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    collection_id: Uuid,
) -> GraphQLResult<bool> {
    let world_id = require_collection_authority(state, user_id, is_admin, collection_id).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    sqlx::query!("DELETE FROM world_collections WHERE id = $1", collection_id)
        .execute(&mut *conn)
        .await
        .map(|done| done.rows_affected() > 0)
        .map_err(|e| Error::new(format!("Failed to delete collection: {e}")))
}

/// Testable core of `addCollectionMember` (FR-001a, FR-003, FR-005a).
pub async fn add_collection_member_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: AddCollectionMemberInput,
) -> GraphQLResult<CollectionMember> {
    let world_id =
        require_collection_authority(state, user_id, is_admin, input.collection_id).await?;

    // 049 FR-053: uploaded content is refused *as* uploaded, before its type
    // is asked about. Otherwise a book entry would meet "a collection cannot
    // hold a compendium_entry" — true, and useless to somebody who needs to
    // know why and what they can do instead.
    //
    // This is the phrasing, not the rule. The rule is the database guard on
    // `world_collection_members`, which refuses the insert below whether or
    // not anything here asked first.
    //
    // Somebody else's book must read as no book at all (049 FR-055a), so the
    // reason is given only for content this world already reads. Anything
    // else falls through to the checks below and is refused exactly as an id
    // naming nothing would be.
    if membership::origin_of(state, &input.member_type, input.member_id).await?
        == Some(ContentOrigin::Uploaded)
        && membership::read_by_world(state, world_id, &input.member_type, input.member_id).await?
    {
        return Err(Error::new(LeaveRefusal::Uploaded.message()));
    }

    if !is_known_member_type(&input.member_type) {
        return Err(Error::new(format!(
            "A collection cannot hold a {}",
            input.member_type
        )));
    }

    // FR-003: the artifact belongs to this collection's world. Checked before
    // anything else that could reveal something about it.
    let member_world = artifact_world(state, &input.member_type, input.member_id).await?;
    match member_world {
        None => return Err(Error::new("That content could not be found")),
        Some(id) if id != world_id => {
            return Err(Error::new(
                "A collection can only hold content from its own world",
            ));
        }
        Some(_) => {}
    }

    // FR-001a: refuse restricted content, and say why.
    if let Some(reason) =
        membership::restriction_reason(state, &input.member_type, input.member_id).await?
    {
        return Err(Error::new(reason));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let full = || {
        Error::new(format!(
            "This collection already holds the maximum of {MAX_MEMBERS} items. \
             Remove something before adding more."
        ))
    };
    let added: Result<Option<CollectionMember>, sqlx::Error> = async {
        use sqlx::Connection as _;
        let mut tx = conn.begin().await?;
        // FR-005a, inside the transaction: two concurrent adds must not both
        // see 99 and both succeed.
        let current = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM world_collection_members
               WHERE collection_id = $1"#,
            input.collection_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        if current >= MAX_MEMBERS {
            // Refused at add time with the limit named — never silently
            // truncated, and never accepted here to fail at copy time. The
            // transaction rolls back as it drops.
            return Ok(None);
        }

        let member = sqlx::query_as!(
            CollectionMember,
            "INSERT INTO world_collection_members (id, collection_id, member_type, member_id,
                 sort_order, added_by)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING id, collection_id, member_type, member_id, sort_order, added_by,
                       created_at",
            Uuid::now_v7(),
            input.collection_id,
            input.member_type,
            input.member_id,
            current as i32,
            user_id,
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(member))
    }
    .await;
    match added {
        Ok(Some(member)) => Ok(member),
        Ok(None) => Err(full()),
        Err(e) if crate::db::Failure::of(&e).is_unique() => {
            Err(Error::new("That content is already in this collection"))
        }
        // The guard's own refusal. Reached when something moved between the
        // questions above and this write — the artifact deleted, say — and
        // phrased for a person all the same.
        Err(other) => match refusal_from_database_pg(&other) {
            Some(refusal) => Err(Error::new(refusal.message())),
            None => Err(Error::new(format!("Failed to add to collection: {other}"))),
        },
    }
}

/// Testable core of `removeCollectionMember` (FR-004).
///
/// Deletes the membership row and nothing else. The artifact stays where it is.
pub async fn remove_collection_member_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    collection_id: Uuid,
    member_id: Uuid,
) -> GraphQLResult<bool> {
    let world_id = require_collection_authority(state, user_id, is_admin, collection_id).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    sqlx::query!(
        "DELETE FROM world_collection_members WHERE collection_id = $1 AND member_id = $2",
        collection_id,
        member_id,
    )
    .execute(&mut *conn)
    .await
    .map(|done| done.rows_affected() > 0)
    .map_err(|e| Error::new(format!("Failed to remove from collection: {e}")))
}

/// Which world an artifact belongs to, or `None` if it does not exist.
pub async fn artifact_world(
    state: &AppState,
    member_type: &str,
    member_id: Uuid,
) -> GraphQLResult<Option<Uuid>> {
    let found = match member_type {
        "actor" => {
            sqlx::query_scalar!(
                "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
                member_id
            )
            .fetch_optional(&state.pg)
            .await
        }
        "item" => {
            sqlx::query_scalar!(
                "SELECT world_id FROM world_items WHERE id = $1 LIMIT 1",
                member_id
            )
            .fetch_optional(&state.pg)
            .await
        }
        "ability" => {
            sqlx::query_scalar!(
                "SELECT world_id FROM world_abilities WHERE id = $1 LIMIT 1",
                member_id
            )
            .fetch_optional(&state.pg)
            .await
        }
        "lore" => {
            sqlx::query_scalar!(
                "SELECT world_id FROM world_lore_entries WHERE id = $1 LIMIT 1",
                member_id
            )
            .fetch_optional(&state.pg)
            .await
        }
        "scene" => {
            sqlx::query_scalar!(
                "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
                member_id
            )
            .fetch_optional(&state.pg)
            .await
        }
        other => return Err(Error::new(format!("Unknown member type: {other}"))),
    };
    found.map_err(|e| Error::new(e.to_string()))
}

/// Testable core of `worldCollections` (FR-020's permitted exception).
///
/// One world, to a caller with authority over it. **This is the only listing
/// surface in the feature**, and it must stay that way: ADR-069's
/// determination that a link-shared collection is not a repository rests on
/// there being nothing to enumerate.
pub async fn world_collections_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<Vec<GraphQLCollection>> {
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "You must be the DM (Owner or GM) of this world to see its collections",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let listed: Result<Vec<GraphQLCollection>, sqlx::Error> = async {
        let rows = sqlx::query_as!(
            Collection,
            "SELECT id, world_id, name, description, created_by, updated_by, created_at,
                    updated_at
             FROM world_collections WHERE world_id = $1 ORDER BY created_at DESC",
            world_id,
        )
        .fetch_all(&mut *conn)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let count = sqlx::query_scalar!(
                r#"SELECT count(*) AS "count!" FROM world_collection_members
                   WHERE collection_id = $1"#,
                row.id,
            )
            .fetch_one(&mut *conn)
            .await?;
            out.push(GraphQLCollection {
                id: row.id,
                world_id: row.world_id,
                name: row.name,
                description: row.description,
                member_count: count as i32,
                created_at: row.created_at,
                updated_at: row.updated_at,
            });
        }
        Ok(out)
    }
    .await;
    listed.map_err(|e| Error::new(e.to_string()))
}

/// Testable core of `collectionMembers`.
pub async fn collection_members_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    collection_id: Uuid,
) -> GraphQLResult<Vec<GraphQLCollectionMember>> {
    require_collection_authority(state, user_id, is_admin, collection_id).await?;

    sqlx::query_as!(
        CollectionMember,
        "SELECT id, collection_id, member_type, member_id, sort_order, added_by, created_at
         FROM world_collection_members WHERE collection_id = $1 ORDER BY sort_order ASC",
        collection_id,
    )
    .fetch_all(&state.pg)
    .await
    .map(|rows| rows.into_iter().map(Into::into).collect())
    .map_err(|e| Error::new(e.to_string()))
}

#[derive(Default)]
pub struct CollectionQuery;

#[async_graphql::Object]
impl CollectionQuery {
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_collections(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLCollection>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        world_collections_impl(state, user.user_id, user.is_admin, world_id).await
    }

    async fn collection_members(
        &self,
        ctx: &Context<'_>,
        collection_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLCollectionMember>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        collection_members_impl(state, user.user_id, user.is_admin, collection_id).await
    }
}

#[derive(Default)]
pub struct CollectionMutation;

#[async_graphql::Object]
impl CollectionMutation {
    async fn create_collection(
        &self,
        ctx: &Context<'_>,
        input: CreateCollectionInput,
    ) -> GraphQLResult<GraphQLCollection> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let row = create_collection_impl(state, user.user_id, user.is_admin, input).await?;
        Ok(GraphQLCollection {
            id: row.id,
            world_id: row.world_id,
            name: row.name,
            description: row.description,
            member_count: 0,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    async fn update_collection(
        &self,
        ctx: &Context<'_>,
        input: UpdateCollectionInput,
    ) -> GraphQLResult<GraphQLCollection> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let collection_id = input.collection_id;
        let row = update_collection_impl(state, user.user_id, user.is_admin, input).await?;
        let members =
            collection_members_impl(state, user.user_id, user.is_admin, collection_id).await?;
        Ok(GraphQLCollection {
            id: row.id,
            world_id: row.world_id,
            name: row.name,
            description: row.description,
            member_count: members.len() as i32,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    async fn delete_collection(
        &self,
        ctx: &Context<'_>,
        collection_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        delete_collection_impl(state, user.user_id, user.is_admin, collection_id).await
    }

    async fn add_collection_member(
        &self,
        ctx: &Context<'_>,
        input: AddCollectionMemberInput,
    ) -> GraphQLResult<GraphQLCollectionMember> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        add_collection_member_impl(state, user.user_id, user.is_admin, input)
            .await
            .map(Into::into)
    }

    async fn remove_collection_member(
        &self,
        ctx: &Context<'_>,
        collection_id: Uuid,
        member_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        remove_collection_member_impl(state, user.user_id, user.is_admin, collection_id, member_id)
            .await
    }
}

#[cfg(test)]
#[path = "mutations_collections_tests.rs"]
mod tests;
