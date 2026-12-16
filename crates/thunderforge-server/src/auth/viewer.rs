//! Who a read is answered for (spec 105, research R6).
//!
//! # The rule
//!
//! Every read in a world is answered for a [`Viewer`]. Usually that is the
//! caller. A Game Master may instead ask to see the world **as one of its
//! members**, by sending [`VIEW_AS_HEADER`] with that member's user id. The
//! header is honoured only when:
//!
//! - the caller runs the world being read (Owner, GM, or a site admin), and
//! - the named user is a member of that world.
//!
//! Otherwise it is ignored and the caller reads as themselves. A player who
//! sends the header learns nothing by it: they read exactly what they would
//! have read without it.
//!
//! Under the header, every mutation in the request is refused, whoever sends
//! it ([`ViewAsGuard`]). Seeing a world as a player is for looking; a change
//! made "as" someone else would put words in their mouth.
//!
//! # A Game Master's assistant, connected as their character (spec 107 R6)
//!
//! [`reading_as`] runs a read as the caller's own character, as its player
//! would see it: every [`Viewer`] built inside it has
//! [`Viewer::as_character`] set, so [`Viewer::runs_world`] answers `false`
//! and the only actor the caller holds is that character. Only the MCP
//! executor uses it, for queries under a Game Master's character connection;
//! never for a mutation.
//!
//! # Why a header and not an argument
//!
//! The pages this spec builds read many queries per screen. An argument on
//! each would have to be threaded through every one, and a page that forgot
//! one would quietly show the Game Master's view under a banner saying
//! otherwise. The header rides on every request the page makes.

use std::sync::Arc;

use async_graphql::extensions::{Extension, ExtensionContext, ExtensionFactory, NextParseQuery};
use async_graphql::parser::types::{ExecutableDocument, OperationType};
use async_graphql::{Context, Error, Result as GraphQLResult, ServerError, Variables};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::world_membership::{
    actor_in_world, actor_in_world_pg, require_world_member, require_world_member_pg,
};
use crate::graphql::helpers::{app_state, authenticated_user};

/// The request header naming the member a Game Master wants to see the world as.
pub const VIEW_AS_HEADER: &str = "x-tf-view-as";

/// The refusal every mutation meets while a request sees the world as a player.
pub const VIEWING_AS_REFUSAL: &str = "Viewing as a player: changes are off";

/// What the request asked for, read once from its headers. `None` when the
/// header is absent or is not a user id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewAsRequest(pub Option<Uuid>);

tokio::task_local! {
    static READING_AS: Uuid;
}

/// Runs a read as the caller's own `character`, as its player would see it
/// (spec 107 R6). Every [`Viewer`] built inside reads as that character, and
/// every [`is_dm_of_world`](crate::auth::world_membership::is_dm_of_world)
/// check answers `false`, since most reads ask that rather than a viewer.
/// Never wraps a mutation: a write's permission checks stay the Game
/// Master's, narrowed by the MCP reach check instead.
///
/// The scope does not cross `spawn_blocking`: build the viewer before it.
pub async fn reading_as<F: std::future::Future>(character: Uuid, read: F) -> F::Output {
    READING_AS.scope(character, read).await
}

/// The character a read is answered for, inside [`reading_as`].
pub fn reading_as_character() -> Option<Uuid> {
    READING_AS.try_with(|c| *c).ok()
}

/// True inside [`reading_as`].
pub fn is_reading_as_player() -> bool {
    reading_as_character().is_some()
}

impl ViewAsRequest {
    pub fn from_header(value: Option<&str>) -> Self {
        ViewAsRequest(value.and_then(|v| Uuid::parse_str(v.trim()).ok()))
    }
}

/// Who one read in one world is answered for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewer {
    /// The user whose view is being answered.
    pub user_id: Uuid,
    /// Whether that user is a site admin. Always false when viewing as.
    pub is_admin: bool,
    /// True when a Game Master is seeing the world as `user_id`.
    pub viewing_as: bool,
    /// The caller's own character, when they read their world as its player
    /// (spec 107 R6): [`Viewer::runs_world`] is then `false` whatever their
    /// role, and that character is the only actor they hold.
    pub as_character: Option<Uuid>,
}

impl Viewer {
    /// The caller themselves, with no view-as.
    ///
    /// Inside [`reading_as`] the caller reads as their character. That scope
    /// does not cross `spawn_blocking`, so build the viewer before it.
    pub fn caller(user_id: Uuid, is_admin: bool) -> Self {
        let as_character = reading_as_character();
        Viewer {
            user_id,
            is_admin: is_admin && as_character.is_none(),
            viewing_as: as_character.is_some(),
            as_character,
        }
    }

    /// Whether this viewer runs `world_id`.
    pub fn runs_world(&self, conn: &mut PgConnection, world_id: Uuid) -> bool {
        self.as_character.is_none()
            && actor_in_world(conn, self.user_id, self.is_admin, world_id).runs_the_world()
    }

    /// [`Viewer::runs_world`] through sqlx (spec 109).
    pub async fn runs_world_pg(&self, conn: &mut sqlx::PgConnection, world_id: Uuid) -> bool {
        self.as_character.is_none()
            && actor_in_world_pg(conn, self.user_id, self.is_admin, world_id)
                .await
                .runs_the_world()
    }
}

/// Decides the [`Viewer`] for one read in one world. See the module docs.
pub fn viewer_for_sync(
    conn: &mut PgConnection,
    caller_id: Uuid,
    caller_is_admin: bool,
    requested: ViewAsRequest,
    world_id: Uuid,
) -> Viewer {
    let caller = Viewer::caller(caller_id, caller_is_admin);
    let Some(target) = requested.0 else {
        return caller;
    };
    if target == caller_id || !caller.runs_world(conn, world_id) {
        return caller;
    }
    if require_world_member(conn, target, world_id).is_err() {
        return caller;
    }
    Viewer {
        user_id: target,
        is_admin: false,
        viewing_as: true,
        as_character: None,
    }
}

/// [`viewer_for_sync`] through sqlx (spec 109).
pub async fn viewer_for_sync_pg(
    conn: &mut sqlx::PgConnection,
    caller_id: Uuid,
    caller_is_admin: bool,
    requested: ViewAsRequest,
    world_id: Uuid,
) -> Viewer {
    let caller = Viewer::caller(caller_id, caller_is_admin);
    let Some(target) = requested.0 else {
        return caller;
    };
    if target == caller_id || !caller.runs_world_pg(conn, world_id).await {
        return caller;
    }
    if require_world_member_pg(conn, target, world_id)
        .await
        .is_err()
    {
        return caller;
    }
    Viewer {
        user_id: target,
        is_admin: false,
        viewing_as: true,
        as_character: None,
    }
}

/// Who a by-id read is answered for, before its world is known: the caller,
/// or the caller reading as their character under [`reading_as`]. The view-as
/// header is not honoured here, as these reads never honoured it.
pub fn reader(ctx: &Context<'_>) -> GraphQLResult<Viewer> {
    let user = authenticated_user(ctx)?;
    Ok(Viewer::caller(user.user_id, user.is_admin))
}

/// [`viewer_for_sync`] for the caller of a GraphQL request.
pub async fn viewer_for(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<Viewer> {
    let user = authenticated_user(ctx)?;
    let (caller_id, caller_is_admin) = (user.user_id, user.is_admin);
    if reading_as_character().is_some() {
        return Ok(Viewer::caller(caller_id, caller_is_admin));
    }
    let requested = ctx.data_opt::<ViewAsRequest>().copied().unwrap_or_default();
    if requested.0.is_none() {
        return Ok(Viewer::caller(caller_id, caller_is_admin));
    }
    let state = app_state(ctx)?;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    Ok(viewer_for_sync_pg(&mut conn, caller_id, caller_is_admin, requested, world_id).await)
}

/// Refuses every mutation in a request that carries [`VIEW_AS_HEADER`].
///
/// It refuses whether or not the header would have been honoured: the client
/// sets it only while it shows the "seeing as" banner, and a change sent
/// under that banner was not meant as the caller's own.
pub struct ViewAsGuard;

impl ExtensionFactory for ViewAsGuard {
    fn create(&self) -> Arc<dyn Extension> {
        Arc::new(ViewAsGuardExtension)
    }
}

struct ViewAsGuardExtension;

#[async_trait::async_trait]
impl Extension for ViewAsGuardExtension {
    async fn parse_query(
        &self,
        ctx: &ExtensionContext<'_>,
        query: &str,
        variables: &Variables,
        next: NextParseQuery<'_>,
    ) -> Result<ExecutableDocument, ServerError> {
        let document = next.run(ctx, query, variables).await?;
        let viewing_as = ctx
            .data_opt::<ViewAsRequest>()
            .is_some_and(|requested| requested.0.is_some())
            || is_reading_as_player();
        if viewing_as && is_mutation(&document) {
            return Err(ServerError::new(VIEWING_AS_REFUSAL, None));
        }
        Ok(document)
    }
}

fn is_mutation(document: &ExecutableDocument) -> bool {
    document
        .operations
        .iter()
        .any(|(_, operation)| operation.node.ty == OperationType::Mutation)
}

#[cfg(test)]
#[path = "viewer_tests.rs"]
mod tests;
