//! Spec 106 US4: planning, granting and revoking rewards.
//!
//! Only the Game Master plans, grants and revokes, never while play is
//! paused. A grant applies and records in one transaction (Q3 A); after it
//! commits, every client re-reads through the objectives nudge and the
//! sheet-changed events written with it.

use async_graphql::{Context, Error, Result as GraphQLResult};
use uuid::Uuid;

use crate::auth::viewer::viewer_for;
use crate::graphql::app_state;
use crate::graphql::objectives::{
    conn_of, db_pg, member_view, not_found, refused, reread, view_pg, world_of_objective, writer,
};
use crate::graphql::objectives_types::GraphQLObjective;
use crate::graphql::rewards_types::{
    GrantRewardInput, GraphQLRewardGrant, GraphQLRewardUnit, PlannedRewardInput, grant_view_pg,
    units_view,
};
use crate::objectives::grant::{self, GrantDraft, Granted, Share};
use crate::objectives::manifest::{SystemRewards, rewards_for_system};
use crate::objectives::rewards;

/// The world's reward units, read from its system's manifest.
async fn units_of(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<SystemRewards> {
    let state = app_state(ctx)?;
    let mut conn = conn_of(state).await?;
    let system = crate::world_system_settings::system_of_world_pg(&mut conn, world_id)
        .await
        .map_err(db_pg)?;
    Ok(match system {
        Some(system) => (*rewards_for_system(&state.directories.systems_dir, &system)).clone(),
        None => SystemRewards::default(),
    })
}

async fn world_of_reward(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<Uuid> {
    let state = app_state(ctx)?;
    let mut conn = conn_of(state).await?;
    rewards::owner_pg(&mut conn, id)
        .await
        .map_err(db_pg)?
        .map(|(world, _)| world)
        .ok_or_else(|| Error::new("Reward not found"))
}

/// The grant as the Game Master who just changed it reads it.
async fn grant_for(
    ctx: &Context<'_>,
    world_id: Uuid,
    granted: Granted,
) -> GraphQLResult<GraphQLRewardGrant> {
    let viewer = viewer_for(ctx, world_id).await?;
    let state = app_state(ctx)?;
    let mut conn = conn_of(state).await?;
    let view = view_pg(state, &mut conn, viewer, world_id).await?;
    grant_view_pg(&mut conn, &view, granted)
        .await
        .map_err(db_pg)?
        .ok_or_else(not_found)
}

#[derive(Default)]
pub struct RewardsQuery;

#[async_graphql::Object]
impl RewardsQuery {
    /// Spec 106 (FR-018): the currencies and advancement the world's game
    /// system declares. Empty when it declares none: items, boons and text
    /// are still offered.
    async fn reward_units(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLRewardUnit>> {
        let viewer = member_view(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let mut conn = conn_of(state).await?;
        let view = view_pg(state, &mut conn, viewer, world_id).await?;
        Ok(units_view(&view))
    }
}

#[derive(Default)]
pub struct RewardsMutation;

#[async_graphql::Object]
impl RewardsMutation {
    /// Plans a reward on an objective or one of its steps, hidden from
    /// players until granted unless marked known (FR-025).
    #[graphql(directive = crate::mcp::directive::mcp::apply("objectives:write".to_owned(), Some("objective".to_owned())))]
    async fn add_planned_reward(
        &self,
        ctx: &Context<'_>,
        objective_id: Uuid,
        input: PlannedRewardInput,
    ) -> GraphQLResult<GraphQLObjective> {
        let world_id = world_of_objective(ctx, objective_id).await?;
        let units = units_of(ctx, world_id).await?;
        let draft = input.into();
        let (mut conn, by) = writer(ctx, world_id).await?;
        rewards::add_pg(&mut conn, &units, objective_id, by, draft)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply("objectives:write".to_owned(), Some("objective".to_owned())))]
    async fn update_planned_reward(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        input: PlannedRewardInput,
    ) -> GraphQLResult<GraphQLObjective> {
        let world_id = world_of_reward(ctx, id).await?;
        let units = units_of(ctx, world_id).await?;
        let draft = input.into();
        let (mut conn, by) = writer(ctx, world_id).await?;
        let objective_id = rewards::update_pg(&mut conn, &units, id, by, draft)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    /// Removes a planned reward; a grant of it stands by its own record.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn remove_planned_reward(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
    ) -> GraphQLResult<GraphQLObjective> {
        let world_id = world_of_reward(ctx, id).await?;
        let (mut conn, by) = writer(ctx, world_id).await?;
        let objective_id = rewards::remove_pg(&mut conn, id, by)
            .await
            .map_err(refused)?;
        drop(conn);
        reread(ctx, world_id, objective_id).await
    }

    /// Spec 106 (FR-019 to FR-023): grant a planned reward, or one written
    /// now, to the chosen characters. The items, amounts, grant, receipts
    /// and log step are written together, or none of them is.
    async fn grant_reward(
        &self,
        ctx: &Context<'_>,
        input: GrantRewardInput,
    ) -> GraphQLResult<GraphQLRewardGrant> {
        let world_id = input.world_id;
        let units = units_of(ctx, world_id).await?;
        let draft = GrantDraft {
            world_id,
            planned_reward_id: input.planned_reward_id,
            objective_id: input.objective_id,
            task_id: input.task_id,
            kind: input.kind.map(Into::into),
            item_id: input.item_id,
            amount: input.amount,
            unit: input.unit,
            title: input.title,
            body: input.body,
            actor_ids: input.actor_ids,
            share: input.share.map(Into::into).unwrap_or(Share::Each),
        };
        let (mut conn, by) = writer(ctx, world_id).await?;
        let granted = grant::grant_pg(&mut conn, &units, by, draft)
            .await
            .map_err(refused)?;
        drop(conn);
        grant_for(ctx, world_id, granted).await
    }

    /// Spec 106 (FR-024): take a grant back. What is still there is taken
    /// back, never below zero; what is not is recorded on each receipt.
    async fn revoke_reward_grant(
        &self,
        ctx: &Context<'_>,
        grant_id: Uuid,
    ) -> GraphQLResult<GraphQLRewardGrant> {
        let state = app_state(ctx)?;
        let world_id = {
            let mut conn = conn_of(state).await?;
            sqlx::query_scalar!(
                "SELECT world_id FROM world_reward_grants WHERE id = $1",
                grant_id
            )
            .fetch_optional(&mut *conn)
            .await
            .map_err(db_pg)?
            .ok_or_else(|| Error::new("Grant not found"))?
        };
        let units = units_of(ctx, world_id).await?;
        let (mut conn, by) = writer(ctx, world_id).await?;
        let granted = grant::revoke_pg(&mut conn, &units, by, grant_id)
            .await
            .map_err(refused)?;
        drop(conn);
        grant_for(ctx, world_id, granted).await
    }
}
