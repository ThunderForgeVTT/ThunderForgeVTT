//! Spec 018 (User Story 7): `genieSession(worldId)` and
//! `genieResourceHoldings(sessionId, actorId)` — read-side of the Genie
//! session loop. See `contracts/genie-session-loop.md`.

use async_graphql::{Context, Error, Result as GraphQLResult};
use uuid::Uuid;

use super::models::{
    GeniePuzzleClock, GeniePuzzleClockReward, GenieResourceHolding, GenieSession, GenieShopListing,
    GenieTradeProposal,
};
use super::mutations::helpers::{acquire, puzzle_clocks_of_session, world_of_actor};
use super::mutations::{
    require_caller_controls_actor, GraphQLGeniePuzzleClockReward, GraphQLGenieResourceHolding,
    GraphQLGenieSession, GraphQLGenieShopListing, GraphQLGenieTradeProposal,
};
use thunderforge_server::auth::world_membership::require_world_member_pg;
use thunderforge_server::graphql::{app_state, authenticated_user};
use thunderforge_server::state::AppState;

fn build_graphql_session(
    session: GenieSession,
    clocks: Vec<GeniePuzzleClock>,
) -> GraphQLGenieSession {
    // Local re-implementation of mutations_genie_session's private
    // builder (kept private there); trivial enough to duplicate rather
    // than widen that module's visibility for one call site.
    use crate::session::mutations::GraphQLGeniePuzzleClock;
    GraphQLGenieSession {
        id: session.id,
        world_id: session.world_id,
        wishes_remaining: session.wishes_remaining,
        doom_clock_current: session.doom_clock_current,
        doom_clock_max: session.doom_clock_max,
        status: match session.status.as_str() {
            "won" => super::mutations::GenieSessionStatus::Won,
            "lost" => super::mutations::GenieSessionStatus::Lost,
            _ => super::mutations::GenieSessionStatus::Active,
        },
        puzzle_clocks: clocks
            .into_iter()
            .map(GraphQLGeniePuzzleClock::from)
            .collect(),
    }
}

/// The world a session belongs to, or the message every read here gives.
async fn world_of_session(conn: &mut sqlx::PgConnection, session_id: Uuid) -> GraphQLResult<Uuid> {
    sqlx::query_scalar!(
        "SELECT world_id FROM world_genie_sessions WHERE id = $1 LIMIT 1",
        session_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Genie session not found"))
}

/// Refuse a caller who is not in the world.
async fn require_member(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> GraphQLResult<()> {
    require_world_member_pg(conn, user_id, world_id)
        .await
        .map_err(|_| Error::new("You must be a member of this world"))?;
    Ok(())
}

/// Testable core of `GenieSessionQuery::genie_session`. Returns the
/// world's active session, if any — any world member may read it (not
/// GM-only; every connected player needs to see the shared state).
pub async fn genie_session_impl(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
) -> GraphQLResult<Option<GraphQLGenieSession>> {
    let mut conn = acquire(state).await?;
    require_member(&mut conn, user_id, world_id).await?;

    // The latest session, whatever its status. This used to return
    // only an *active* one, which made `null` mean both "never
    // started" and "just won or lost" — and the panel, unable to tell
    // them apart, offered a Game Master "Start Genie session" after
    // every ending (playtest 2026-09-10 P5). A concluded session is
    // still the table's state: its clocks are locked (FR-016) and the
    // outcome stands until the Game Master resets the clocks, which
    // starts the next one.
    let session = sqlx::query_as!(
        GenieSession,
        "SELECT id, world_id, wishes_remaining, doom_clock_current, doom_clock_max, status,
                created_by, created_at, updated_at
         FROM world_genie_sessions WHERE world_id = $1
         ORDER BY created_at DESC LIMIT 1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load Genie session: {e}")))?;

    let Some(session) = session else {
        return Ok(None);
    };

    let clocks = puzzle_clocks_of_session(&mut conn, session.id)
        .await
        .map_err(|e| Error::new(format!("Failed to load Puzzle Clocks: {e}")))?;

    Ok(Some(build_graphql_session(session, clocks)))
}

/// Testable core of `GenieSessionQuery::genie_resource_holdings`.
/// Optionally scoped to a single actor; any world member may read (a
/// player needs to see the whole party's holdings to negotiate trades).
pub async fn genie_resource_holdings_impl(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    actor_id: Option<Uuid>,
) -> GraphQLResult<Vec<GraphQLGenieResourceHolding>> {
    let mut conn = acquire(state).await?;
    let world_id = world_of_session(&mut conn, session_id).await?;
    require_member(&mut conn, user_id, world_id).await?;

    // `$2 IS NULL` stands in for the filter Diesel added only when an
    // actor was given.
    let holdings = sqlx::query_as!(
        GenieResourceHolding,
        "SELECT id, session_id, actor_id, resource_type, quantity, created_at, updated_at
         FROM world_genie_resource_holdings
         WHERE session_id = $1 AND ($2::uuid IS NULL OR actor_id = $2)",
        session_id,
        actor_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load resource holdings: {e}")))?;

    Ok(holdings
        .into_iter()
        .map(GraphQLGenieResourceHolding::from)
        .collect())
}

/// Testable core of `GenieSessionQuery::genie_trade_proposals`. Spec 019:
/// the read-side `proposeResourceTrade`/`acceptResourceTrade` were
/// missing — a player had no way to discover a trade proposed to them.
/// Scoped to proposals still awaiting a response (`status = "pending"`;
/// `accept_resource_trade_impl` flips accepted ones to `"accepted"` via
/// UPDATE, never deletes), naming `actor_id` as the *recipient*
/// (`to_actor_id`) — only that actor's controller (or the world's GM) may
/// see what's been proposed to them, mirroring the same
/// `require_caller_controls_actor` check `acceptResourceTrade` itself
/// already enforces.
pub async fn genie_trade_proposals_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<Vec<GraphQLGenieTradeProposal>> {
    require_caller_controls_actor(state, user_id, is_admin, actor_id).await?;

    let mut conn = acquire(state).await?;
    let proposals = sqlx::query_as!(
        GenieTradeProposal,
        "SELECT id, session_id, from_actor_id, from_resource_type, from_quantity,
                to_actor_id, to_resource_type, to_quantity, status, created_by,
                created_at, updated_at
         FROM world_genie_trade_proposals
         WHERE to_actor_id = $1 AND status = 'pending'
         ORDER BY created_at DESC",
        actor_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load trade proposals: {e}")))?;

    Ok(proposals
        .into_iter()
        .map(GraphQLGenieTradeProposal::from)
        .collect())
}

/// Spec 020: any world member (not just the GM) may browse an NPC's
/// shop listings — matches `genie_session_impl`'s "readable by any world
/// member" precedent above. `stockQuantity` is derived from
/// `world_actor_inventory.quantity` for `(actorId, itemId)`
/// (contracts/genie-economy.md), not stored on the listing row.
pub async fn genie_shop_listings_impl(
    state: &AppState,
    user_id: Uuid,
    actor_id: Uuid,
) -> GraphQLResult<Vec<GraphQLGenieShopListing>> {
    let mut conn = acquire(state).await?;
    let world_id = world_of_actor(&mut conn, actor_id).await?;
    require_member(&mut conn, user_id, world_id).await?;

    let rows = sqlx::query_as!(
        GenieShopListing,
        "SELECT id, actor_id, item_id, price_kind, price_resource_type, price_resource_amount,
                price_item_id, price_item_quantity, created_by, created_at
         FROM world_genie_shop_listings WHERE actor_id = $1
         ORDER BY created_at ASC",
        actor_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load shop listings: {e}")))?;

    let mut listings = Vec::with_capacity(rows.len());
    for row in rows {
        let stock =
            super::mutations::shop::load_stock_quantity(&mut conn, row.actor_id, row.item_id)
                .await
                .map_err(|e| Error::new(format!("Failed to load stock: {e}")))?;
        listings.push((row, stock));
    }

    Ok(listings
        .into_iter()
        .map(|(row, stock)| GraphQLGenieShopListing {
            id: row.id,
            actor_id: row.actor_id,
            item_id: row.item_id,
            price_kind: row.price_kind,
            price_resource_type: row.price_resource_type,
            price_resource_amount: row.price_resource_amount,
            price_item_id: row.price_item_id,
            price_item_quantity: row.price_item_quantity,
            stock_quantity: stock,
        })
        .collect())
}

/// Any world member may view a clock's configured rewards (the GM's
/// authoring UI and, potentially, a player checking what a clock pays
/// out both need this — no reason to restrict reads when configuration
/// itself is already GM-only).
pub async fn genie_puzzle_clock_rewards_impl(
    state: &AppState,
    user_id: Uuid,
    clock_id: Uuid,
) -> GraphQLResult<Vec<GraphQLGeniePuzzleClockReward>> {
    let mut conn = acquire(state).await?;
    let session_id = sqlx::query_scalar!(
        "SELECT session_id FROM world_genie_puzzle_clocks WHERE id = $1 LIMIT 1",
        clock_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Puzzle Clock not found"))?;
    let world_id = world_of_session(&mut conn, session_id).await?;
    require_member(&mut conn, user_id, world_id).await?;

    let rewards = sqlx::query_as!(
        GeniePuzzleClockReward,
        "SELECT id, clock_id, trigger_segment, reward_resource_type, reward_resource_amount,
                reward_item_id, reward_item_quantity, recipient_mode, granted_at, created_by,
                created_at
         FROM world_genie_puzzle_clock_rewards WHERE clock_id = $1
         ORDER BY trigger_segment ASC",
        clock_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load Puzzle Clock rewards: {e}")))?;

    Ok(rewards
        .into_iter()
        .map(GraphQLGeniePuzzleClockReward::from)
        .collect())
}

#[derive(Default)]
pub struct GenieSessionQuery;

#[async_graphql::Object]
impl GenieSessionQuery {
    async fn genie_session(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Option<GraphQLGenieSession>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        genie_session_impl(state, auth_user.user_id, world_id).await
    }

    /// What the table has asked for with its wishes, oldest first (FR-014).
    async fn genie_wish_log(
        &self,
        ctx: &Context<'_>,
        session_id: Uuid,
    ) -> GraphQLResult<Vec<super::wish_log::GraphQLGenieWishEntry>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        super::wish_log::genie_wish_log_impl(state, auth_user.user_id, session_id).await
    }

    async fn genie_resource_holdings(
        &self,
        ctx: &Context<'_>,
        session_id: Uuid,
        actor_id: Option<Uuid>,
    ) -> GraphQLResult<Vec<GraphQLGenieResourceHolding>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        genie_resource_holdings_impl(state, auth_user.user_id, session_id, actor_id).await
    }

    async fn genie_trade_proposals(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLGenieTradeProposal>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        genie_trade_proposals_impl(state, auth_user.user_id, auth_user.is_admin, actor_id).await
    }

    async fn genie_shop_listings(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLGenieShopListing>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        genie_shop_listings_impl(state, auth_user.user_id, actor_id).await
    }

    async fn genie_puzzle_clock_rewards(
        &self,
        ctx: &Context<'_>,
        clock_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLGeniePuzzleClockReward>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        genie_puzzle_clock_rewards_impl(state, auth_user.user_id, clock_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::mutations::{
        propose_resource_trade_impl, start_genie_session_impl, StartGenieSessionInput,
    };
    use crate::session::test_fixtures::{insert_test_actor, insert_test_item, stock_item};
    use thunderforge_server::test_support::pg::{
        insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use thunderforge_server::test_support::test_app_state;

    #[tokio::test]
    async fn genie_session_returns_none_when_no_active_session_exists() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let result = genie_session_impl(&state, owner_id, world_id)
            .await
            .unwrap();
        assert!(result.is_none());
    }

    /// Playtest 2026-09-10 P5: a won or lost session is still the table's
    /// state. Before, the query answered `None` for it, and the panel could
    /// not tell "just lost" from "never started" — so it offered a Game
    /// Master "Start Genie session" after every ending.
    #[tokio::test]
    async fn a_concluded_session_is_still_returned() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        start_genie_session_impl(
            &state,
            owner_id,
            false,
            StartGenieSessionInput {
                world_id,
                doom_clock_max: 6,
            },
        )
        .await
        .unwrap();

        sqlx::query!(
            "UPDATE world_genie_sessions SET status = 'lost' WHERE world_id = $1",
            world_id
        )
        .execute(&state.pg)
        .await
        .unwrap();

        let result = genie_session_impl(&state, owner_id, world_id)
            .await
            .unwrap();
        assert!(
            result.is_some(),
            "a lost session must still be returned, so the panel can show the \
             outcome and offer to reset the clocks",
        );
    }

    #[tokio::test]
    async fn genie_session_visible_to_any_world_member_not_just_the_gm() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        start_genie_session_impl(
            &state,
            owner_id,
            false,
            StartGenieSessionInput {
                world_id,
                doom_clock_max: 6,
            },
        )
        .await
        .unwrap();

        let result = genie_session_impl(&state, player_id, world_id)
            .await
            .unwrap();
        assert!(
            result.is_some(),
            "a player, not just the GM, should be able to read the session's shared state"
        );
        assert_eq!(result.unwrap().wishes_remaining, 3);
    }

    #[tokio::test]
    async fn genie_trade_proposals_lists_only_pending_proposals_addressed_to_the_actor() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let from_actor = insert_test_actor(&mut conn, world_id, scene_id, owner_id);
        let unrelated_actor = insert_test_actor(&mut conn, world_id, scene_id, owner_id);
        // A different owner so accept_resource_trade_impl's self-accept
        // rejection (caller == proposal.created_by) doesn't fire below —
        // all proposals here are created by `owner_id`.
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let to_actor = insert_test_actor(&mut conn, world_id, scene_id, player_id);

        let session = start_genie_session_impl(
            &state,
            owner_id,
            false,
            StartGenieSessionInput {
                world_id,
                doom_clock_max: 6,
            },
        )
        .await
        .unwrap();

        // Not addressed to `to_actor` — must not show up.
        propose_resource_trade_impl(
            &state,
            owner_id,
            false,
            session.id,
            from_actor,
            "insight".to_string(),
            1,
            unrelated_actor,
            "favor".to_string(),
            1,
        )
        .await
        .unwrap();

        let pending = propose_resource_trade_impl(
            &state,
            owner_id,
            false,
            session.id,
            from_actor,
            "insight".to_string(),
            2,
            to_actor,
            "favor".to_string(),
            1,
        )
        .await
        .unwrap();

        let accepted = propose_resource_trade_impl(
            &state,
            owner_id,
            false,
            session.id,
            from_actor,
            "insight".to_string(),
            3,
            to_actor,
            "essence".to_string(),
            1,
        )
        .await
        .unwrap();
        // Flip status directly rather than driving the real
        // acceptResourceTrade mutation (which also enforces holdings
        // sufficiency) — irrelevant to what this query's own "pending
        // only" filter is testing.
        sqlx::query!(
            "UPDATE world_genie_trade_proposals SET status = 'accepted' WHERE id = $1",
            accepted.id
        )
        .execute(&state.pg)
        .await
        .unwrap();

        let result = genie_trade_proposals_impl(&state, owner_id, false, to_actor)
            .await
            .unwrap();

        assert_eq!(
            result.len(),
            1,
            "only the still-pending proposal addressed to to_actor should be listed"
        );
        assert_eq!(result[0].id, pending.id);
    }

    #[tokio::test]
    async fn genie_trade_proposals_rejects_a_caller_who_does_not_control_the_actor() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let to_actor = insert_test_actor(&mut conn, world_id, scene_id, owner_id);
        let stranger_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, stranger_id, "Player");

        let result = genie_trade_proposals_impl(&state, stranger_id, false, to_actor).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn genie_shop_listings_readable_by_any_world_member_and_derives_stock() {
        use crate::session::mutations::{create_shop_listing_impl, GenieShopPriceKind};

        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let npc = insert_test_actor(&mut conn, world_id, scene_id, owner_id);

        let item_id = insert_test_item(&mut conn, world_id, owner_id, "Test Item");
        stock_item(&mut conn, npc, item_id, 2, owner_id);

        create_shop_listing_impl(
            &state,
            owner_id,
            false,
            npc,
            item_id,
            GenieShopPriceKind::Resource,
            Some("insight".to_string()),
            Some(1),
            None,
            None,
        )
        .await
        .unwrap();

        let listings = genie_shop_listings_impl(&state, player_id, npc)
            .await
            .unwrap();
        assert_eq!(listings.len(), 1);
        assert_eq!(
            listings[0].stock_quantity, 2,
            "stock is derived from world_actor_inventory.quantity"
        );
    }
}
