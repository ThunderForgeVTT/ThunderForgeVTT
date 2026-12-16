//! Spec 106 US6: where an item came from, and who received an item.
//!
//! `inventoryOrigins` answers whoever may see the character's inventory.
//! `itemReceipts` answers whoever may see the item, listing only the
//! characters they may see. A grant is attached as the reader may read it:
//! a recipient sees the reward, and the objective's title only if the
//! objective is shown to them.

use async_graphql::{Context, Enum, Error, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::auth::npc_visibility::{is_actor_visible_sync_pg, require_actor_visible};
use crate::auth::viewer::viewer_for;
use crate::graphql::objectives::{conn_of, db_pg};
use crate::graphql::objectives_types::View;
use crate::graphql::rewards_types::{GraphQLRewardGrant, grant_view_pg};
use crate::graphql::types::ActorPermissionLevel;
use crate::graphql::{app_state, authenticated_user};
use crate::objectives::models::Movement;
use crate::objectives::tracing::{self, Reason};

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
async fn movement_view(
    conn: &mut sqlx::PgConnection,
    view: &View,
    m: Movement,
) -> Result<Option<GraphQLMovement>, sqlx::Error> {
    let Some(reason) = Reason::from_db(&m.reason) else {
        return Ok(None);
    };
    let actor_label = sqlx::query_scalar!(
        "SELECT label FROM world_actors WHERE id = $1 LIMIT 1",
        m.actor_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or_default();
    let by_name = sqlx::query_scalar!(
        "SELECT username FROM users WHERE id = $1 LIMIT 1",
        m.created_by
    )
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or_default();
    let grant = match m.grant_id {
        Some(id) => {
            let granted = crate::objectives::grant::load_pg(&mut *conn, id).await?;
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
            grant_view_pg(&mut *conn, &view_for_row, granted).await?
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
        let mut conn = conn_of(state).await?;
        let view = View::new_pg(&mut conn, viewer, world_id, &state.directories.systems_dir)
            .await
            .map_err(db_pg)?;
        let mut out = Vec::new();
        for m in tracing::origins_pg(&mut conn, actor_id)
            .await
            .map_err(db_pg)?
        {
            if let Some(row) = movement_view(&mut conn, &view, m).await.map_err(db_pg)? {
                out.push(row);
            }
        }
        Ok(out)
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
        let mut conn = conn_of(state).await?;
        let view = View::new_pg(&mut conn, viewer, world_id, &state.directories.systems_dir)
            .await
            .map_err(db_pg)?;
        let gm = view.runs_world();
        let mut out = Vec::new();
        for m in tracing::receipts_of_item_pg(&mut conn, item_id)
            .await
            .map_err(db_pg)?
        {
            if !gm
                && !is_actor_visible_sync_pg(&mut conn, viewer, m.actor_id)
                    .await
                    .map_err(db_pg)?
            {
                continue;
            }
            if let Some(row) = movement_view(&mut conn, &view, m).await.map_err(db_pg)? {
                out.push(row);
            }
        }
        Ok(out)
    }
}
