//! Spec 106 US6: where an item came from, and who received an item.
//!
//! `inventoryOrigins` answers whoever may see the character's inventory.
//! `itemReceipts` answers whoever may see the item, listing only the
//! characters they may see. A grant is attached as the reader may read it:
//! a recipient sees the reward, and the objective's title only if the
//! objective is shown to them.

use async_graphql::{Context, Enum, Error, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::auth::npc_visibility::{is_actor_visible_sync, require_actor_visible};
use crate::auth::viewer::viewer_for;
use crate::graphql::objectives::{db, with_conn};
use crate::graphql::objectives_types::View;
use crate::graphql::rewards_types::{GraphQLRewardGrant, grant_view};
use crate::graphql::types::ActorPermissionLevel;
use crate::graphql::{app_state, authenticated_user};
use crate::objectives::models::Movement;
use crate::objectives::tracing::{self, Reason};
use crate::schema::{users, world_actors};

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[graphql(name = "InventoryMovementReason")]
pub enum GraphQLMovementReason {
    Reward,
    Added,
    PickedUp,
    Revoked,
}

impl From<Reason> for GraphQLMovementReason {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::Reward => Self::Reward,
            Reason::Added => Self::Added,
            Reason::PickedUp => Self::PickedUp,
            Reason::Revoked => Self::Revoked,
        }
    }
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "InventoryMovement")]
pub struct GraphQLMovement {
    pub id: Uuid,
    pub actor_id: Uuid,
    pub actor_label: String,
    pub item_id: Option<Uuid>,
    pub item_name: String,
    pub quantity: i32,
    pub reason: GraphQLMovementReason,
    pub grant: Option<GraphQLRewardGrant>,
    pub by_name: String,
    pub created_at: DateTime<Utc>,
}

/// One movement as the reader may read it.
///
/// Spec 109: still Diesel, deliberately, with the two reads that call it.
/// Both run on area D's `with_conn` and go through D's `View::new`,
/// `tracing`, `grant::load` and `grant_view`, which decide what a reader may
/// see of a grant (objective sight, held characters, link readers); a sqlx
/// copy of those here would be a second statement of who sees what.
/// TODO(109): switch when area D's twins land (T031).
fn movement_view(
    conn: &mut PgConnection,
    view: &View,
    m: Movement,
) -> QueryResult<Option<GraphQLMovement>> {
    let Some(reason) = Reason::from_db(&m.reason) else {
        return Ok(None);
    };
    let actor_label = world_actors::table
        .find(m.actor_id)
        .select(world_actors::label)
        .first::<String>(conn)
        .optional()?
        .unwrap_or_default();
    let by_name = users::table
        .find(m.created_by)
        .select(users::username)
        .first::<String>(conn)
        .optional()?
        .unwrap_or_default();
    let grant = match m.grant_id {
        Some(id) => {
            let granted = crate::objectives::grant::load(conn, id)?;
            // The reader sees this character's inventory, so the receipt
            // for it is theirs to read even when they hold no other.
            let mut view_for_row = View {
                world_id: view.world_id,
                viewer: view.viewer,
                sight: view.sight.clone(),
                reader: view.reader.clone(),
                held: view.held.clone(),
                units: view.units.clone(),
            };
            view_for_row.held.insert(m.actor_id);
            grant_view(conn, &view_for_row, granted)?
        }
        None => None,
    };
    Ok(Some(GraphQLMovement {
        id: m.id,
        actor_id: m.actor_id,
        actor_label,
        item_id: m.item_id,
        item_name: m.item_name,
        quantity: m.quantity,
        reason: reason.into(),
        grant,
        by_name,
        created_at: m.created_at,
    }))
}

#[derive(Default)]
pub struct TracingQuery;

#[async_graphql::Object]
impl TracingQuery {
    /// Spec 106 (FR-031): what came into and went out of a character's
    /// inventory, newest first. An entry with no movement arrived before
    /// tracing began.
    async fn inventory_origins(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLMovement>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        require_actor_permission(
            state,
            user.user_id,
            user.is_admin,
            actor_id,
            ActorPermissionLevel::Viewer,
        )
        .await?;
        require_actor_visible(state, crate::auth::viewer::reader(ctx)?, actor_id).await?;
        let world_id = sqlx::query_scalar!(
            "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
            actor_id
        )
        .fetch_one(&state.pg)
        .await
        .map_err(|_| Error::new("Actor not found"))?;
        let viewer = viewer_for(ctx, world_id).await?;
        let dir = state.directories.systems_dir.clone();
        with_conn(state, move |conn| {
            let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
            let mut out = Vec::new();
            for m in tracing::origins(conn, actor_id).map_err(db)? {
                if let Some(row) = movement_view(conn, &view, m).map_err(db)? {
                    out.push(row);
                }
            }
            Ok(out)
        })
        .await
    }

    /// Spec 106 (FR-032): who received this item and how, among the
    /// characters the reader may see.
    async fn item_receipts(
        &self,
        ctx: &Context<'_>,
        item_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLMovement>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (user_id, is_admin) = (user.user_id, user.is_admin);
        crate::graphql::queries::item::item_impl(state, user_id, is_admin, item_id).await?;
        let world_id = sqlx::query_scalar!(
            "SELECT world_id FROM world_items WHERE id = $1 LIMIT 1",
            item_id
        )
        .fetch_one(&state.pg)
        .await
        .map_err(|_| Error::new("Item not found"))?;
        let viewer = viewer_for(ctx, world_id).await?;
        let dir = state.directories.systems_dir.clone();
        with_conn(state, move |conn| {
            let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
            let gm = view.runs_world();
            let mut out = Vec::new();
            for m in tracing::receipts_of_item(conn, item_id).map_err(db)? {
                if !gm && !is_actor_visible_sync(conn, viewer, m.actor_id).map_err(db)? {
                    continue;
                }
                if let Some(row) = movement_view(conn, &view, m).map_err(db)? {
                    out.push(row);
                }
            }
            Ok(out)
        })
        .await
    }
}
