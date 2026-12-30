//! A location's views through GraphQL (contracts/graphql.md), for the views
//! editor and for assistants. Every operation needs the right to edit the
//! location's entry, reading included (FR-003, FR-020).

use async_graphql::{Context, Object, Result as GraphQLResult, SimpleObject};
use sqlx::PgConnection;
use uuid::Uuid;

use super::graphql::{
    PictureReferenceKind, ReferencePicture, SuggestedReference, picture_of, require_on, stored,
};
use super::{Caller, PLACE_KIND, ask, database, may_change_views, refusal, store};
use crate::graphql::helpers::app_state;
use crate::image_generation::admission::Requester;
use crate::image_generation::graphql::requester;
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// One view of a location ("the gate from the road"): how the place looks
/// from one spot, for later pictures to be painted from.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct PlaceView {
    pub id: Uuid,
    pub entry_id: Uuid,
    pub name: String,
    /// What is seen from there. Approving a drawn picture sets these to the
    /// words it was drawn from.
    pub words: String,
    /// Null until a picture is approved or uploaded: the view cannot be used
    /// before then.
    pub picture: Option<ReferencePicture>,
}

/// What is asked of an entry's views.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Change,
    /// Allowed on an entry that is no longer a location too.
    Remove,
}

/// One sentence whether the entry or view is absent or not theirs to edit.
fn forbidden() -> async_graphql::Error {
    refusal(
        "FORBIDDEN",
        "You can't see or change the views of this place",
    )
}

/// Refuses whoever may not edit the entry, and an entry that is not a
/// location. A change is refused while the world is paused too.
async fn authorize(
    conn: &mut PgConnection,
    who: &Requester,
    entry_id: Uuid,
    access: Access,
) -> GraphQLResult<()> {
    let entry = sqlx::query!(
        "SELECT world_id, kind FROM world_lore_entries WHERE id = $1",
        entry_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .ok_or_else(forbidden)?;
    let caller = ask::caller(conn, who, entry.world_id).await?;
    if !may_change_views(conn, caller, entry_id).await? {
        return Err(forbidden());
    }
    if access != Access::Remove && entry.kind.as_deref() != Some(PLACE_KIND) {
        return Err(refusal("NOT_A_PLACE", "Only a location can have views"));
    }
    if access != Access::Read {
        refuse_if_paused_pg(conn, entry.world_id).await?;
    }
    Ok(())
}

/// The entry a view belongs to.
async fn entry_of(conn: &mut PgConnection, view_id: Uuid) -> GraphQLResult<Uuid> {
    sqlx::query_scalar!(
        "SELECT lore_entry_id FROM lore_place_views WHERE id = $1",
        view_id
    )
    .fetch_optional(conn)
    .await
    .map_err(database)?
    .ok_or_else(forbidden)
}

/// Refuses an upload before a ticket is issued for it.
pub async fn authorize_upload(
    state: &AppState,
    who: &Requester,
    view_id: Uuid,
) -> GraphQLResult<()> {
    require_on(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let entry_id = entry_of(&mut conn, view_id).await?;
    authorize(&mut conn, who, entry_id, Access::Change).await
}

/// Stores an uploaded view, for the person its ticket was issued to and by
/// their rights now. The view's words stay as they are.
pub async fn store_upload(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    view_id: Uuid,
    bytes: Vec<u8>,
) -> GraphQLResult<ReferencePicture> {
    let who = Requester {
        user_id,
        is_admin,
        connection_id: None,
        assistant_client: None,
    };
    authorize_upload(state, &who, view_id).await?;
    let owner = store::Owner::View { view_id };
    Ok(stored(
        store::approve(state, &owner, None, bytes, user_id).await?,
    ))
}

/// The entry's views in order, for someone already allowed to change them.
async fn views(conn: &mut PgConnection, entry_id: Uuid) -> GraphQLResult<Vec<PlaceView>> {
    let rows = sqlx::query!(
        "SELECT id, name, words, current_version_id FROM lore_place_views
         WHERE lore_entry_id = $1 ORDER BY position",
        entry_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let mut views = Vec::with_capacity(rows.len());
    for row in rows {
        views.push(PlaceView {
            id: row.id,
            entry_id,
            name: row.name,
            words: row.words,
            picture: picture_of(conn, row.current_version_id).await?,
        });
    }
    Ok(views)
}

async fn one(conn: &mut PgConnection, entry_id: Uuid, view_id: Uuid) -> GraphQLResult<PlaceView> {
    views(conn, entry_id)
        .await?
        .into_iter()
        .find(|v| v.id == view_id)
        .ok_or_else(|| refusal("NOT_FOUND", "Not found"))
}

/// The first view of a location that has a picture (FR-011), or nothing for
/// anyone who may not change the views.
pub(super) async fn suggested(
    conn: &mut PgConnection,
    who: Caller,
    world_id: Uuid,
    entry_id: Uuid,
) -> GraphQLResult<Option<SuggestedReference>> {
    let is_place = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM world_lore_entries
                          WHERE id = $1 AND world_id = $2 AND kind = $3) AS "e!""#,
        entry_id,
        world_id,
        PLACE_KIND
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(database)?;
    if !is_place || !may_change_views(conn, who, entry_id).await? {
        return Ok(None);
    }
    Ok(views(conn, entry_id).await?.into_iter().find_map(|view| {
        view.picture.map(|picture| SuggestedReference {
            kind: PictureReferenceKind::View,
            id: view.id,
            name: view.name,
            picture,
        })
    }))
}

#[derive(Default)]
pub struct PlaceViewQuery;

#[Object]
impl PlaceViewQuery {
    /// The views of a location, in order: how the place looks from one spot
    /// or another. The first with a picture is the one suggested for a
    /// picture of the place. For whoever may edit the entry. Only an entry
    /// of the kind `location` has views. See a view's picture with
    /// `pictureReferenceLink`.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn place_views(
        &self,
        ctx: &Context<'_>,
        entry_id: Uuid,
    ) -> GraphQLResult<Vec<PlaceView>> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        require_on(state).await?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        authorize(&mut conn, &who, entry_id, Access::Read).await?;
        views(&mut conn, entry_id).await
    }
}

#[derive(Default)]
pub struct PlaceViewMutation;

#[Object]
impl PlaceViewMutation {
    /// Add a view to a location, last in the list: a `name` ("the gate from
    /// the road", 1-80 characters, unlike the place's other views) and
    /// `words` for what is seen from there (1-2000 characters). At most 12
    /// per place. It has no picture yet: draw one with `generateImage`
    /// (target `PLACE_VIEW`, `id` the view's), or upload one with
    /// `requestPlaceViewUpload`.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn add_place_view(
        &self,
        ctx: &Context<'_>,
        entry_id: Uuid,
        name: String,
        words: String,
    ) -> GraphQLResult<PlaceView> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        require_on(state).await?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        authorize(&mut conn, &who, entry_id, Access::Change).await?;
        let id = store::add_view(&mut conn, entry_id, &name, &words, who.user_id).await?;
        one(&mut conn, entry_id, id).await
    }

    /// Rename a view and change its words; send both. Its picture stays as
    /// it is until another is drawn or uploaded.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn update_place_view(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        name: String,
        words: String,
    ) -> GraphQLResult<PlaceView> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        require_on(state).await?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let entry_id = entry_of(&mut conn, id).await?;
        authorize(&mut conn, &who, entry_id, Access::Change).await?;
        store::reword_view(&mut conn, id, &name, &words, who.user_id).await?;
        one(&mut conn, entry_id, id).await
    }

    /// Put a location's views in order: `ids` names every one of them, each
    /// once. The first with a picture is the one suggested for a picture of
    /// the place.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn reorder_place_views(
        &self,
        ctx: &Context<'_>,
        entry_id: Uuid,
        ids: Vec<Uuid>,
    ) -> GraphQLResult<Vec<PlaceView>> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        require_on(state).await?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        authorize(&mut conn, &who, entry_id, Access::Change).await?;
        store::reorder_views(&mut conn, entry_id, &ids, who.user_id).await?;
        views(&mut conn, entry_id).await
    }

    /// Remove a view and its picture. One still waiting to be painted from
    /// it ends; pictures already made stay as they are.
    #[graphql(directive = mcp::apply("content:delete".to_owned(), None))]
    async fn remove_place_view(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        require_on(state).await?;
        {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
            let entry_id = entry_of(&mut conn, id).await?;
            authorize(&mut conn, &who, entry_id, Access::Remove).await?;
        }
        store::remove_view(state, id).await
    }
}
