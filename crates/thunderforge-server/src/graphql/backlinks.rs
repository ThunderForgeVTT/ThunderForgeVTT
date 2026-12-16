//! Spec 105 US5 (FR-022): what links to a thing, from every kind of text,
//! and what touches it: the characters carrying an item, the characters
//! appearing in a scene, what a character carries.
//!
//! Every list is in the reader's view: a source or a character they may
//! not see is left out, title and all.

use async_graphql::{Context, Enum, Error, Result as GraphQLResult, SimpleObject};
use uuid::Uuid;

use crate::auth::viewer::viewer_for;
use crate::graphql::app_state;
use crate::markdown::links::{LinkReader, LinkTarget};

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    LoreEntry,
    Actor,
    Item,
    Ability,
    Scene,
    /// Spec 106 US7.
    Objective,
}

/// One thing that links here, or touches it.
#[derive(SimpleObject, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "Backlink")]
pub struct GraphQLBacklink {
    pub kind: LinkKind,
    pub id: Uuid,
    pub title: String,
    pub href: String,
}

fn backlink(world_id: Uuid, target: LinkTarget, title: String) -> GraphQLBacklink {
    let (kind, id) = match target {
        LinkTarget::LoreEntry(id) => (LinkKind::LoreEntry, id),
        LinkTarget::Actor(id) => (LinkKind::Actor, id),
        LinkTarget::Item(id) => (LinkKind::Item, id),
        LinkTarget::Ability(id) => (LinkKind::Ability, id),
        LinkTarget::Scene(id) => (LinkKind::Scene, id),
        LinkTarget::Objective(id) => (LinkKind::Objective, id),
    };
    GraphQLBacklink {
        kind,
        id,
        title,
        href: target.href(world_id),
    }
}

/// The reader's view of `world_id`, with the connection it was read on.
pub async fn reader_view_pg(
    ctx: &Context<'_>,
    world_id: Uuid,
) -> GraphQLResult<(sqlx::pool::PoolConnection<sqlx::Postgres>, LinkReader)> {
    let state = app_state(ctx)?;
    let viewer = viewer_for(ctx, world_id).await?;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let reader = LinkReader::for_viewer_pg(&mut conn, viewer, world_id)
        .await
        .map_err(links_failed)?;
    Ok((conn, reader))
}

/// The message every failed links read gets.
pub(crate) fn links_failed(e: sqlx::Error) -> Error {
    Error::new(format!("Failed to load links: {e}"))
}

/// `backlinks` for any kind.
pub async fn backlinks(
    ctx: &Context<'_>,
    world_id: Uuid,
    target: LinkTarget,
) -> GraphQLResult<Vec<GraphQLBacklink>> {
    let (mut conn, reader) = reader_view_pg(ctx, world_id).await?;
    backlinks_pg(&mut conn, world_id, target, &reader)
        .await
        .map_err(links_failed)
}

#[derive(Default)]
pub struct BacklinksQuery;

#[async_graphql::Object]
impl BacklinksQuery {
    /// Spec 105 (FR-022): what links to one thing, for a page's "Linked
    /// from" panel. Empty when the reader may not see the thing itself.
    async fn backlinks(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        kind: LinkKind,
        id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLBacklink>> {
        let target = match kind {
            LinkKind::LoreEntry => LinkTarget::LoreEntry(id),
            LinkKind::Actor => LinkTarget::Actor(id),
            LinkKind::Item => LinkTarget::Item(id),
            LinkKind::Ability => LinkTarget::Ability(id),
            LinkKind::Scene => LinkTarget::Scene(id),
            LinkKind::Objective => LinkTarget::Objective(id),
        };
        let (mut conn, reader) = reader_view_pg(ctx, world_id).await?;
        // `sees` also answers "not in this world" as not seen.
        if !in_world_pg(&mut conn, world_id, target)
            .await
            .map_err(links_failed)?
            || reader
                .sees_pg(&mut conn, target)
                .await
                .map_err(links_failed)?
                != Some(true)
        {
            return Ok(Vec::new());
        }
        backlinks_pg(&mut conn, world_id, target, &reader)
            .await
            .map_err(links_failed)
    }
}

#[path = "backlinks_pg.rs"]
mod pg;
use pg::in_world_pg;
pub use pg::{appearing_pg, backlinks_pg, carried_by_pg, carries_pg};

#[cfg(test)]
#[path = "backlinks_tests.rs"]
mod tests;
