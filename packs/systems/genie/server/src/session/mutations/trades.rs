//! Two-party resource trades, and the one-party spend that needs no
//! counterpart.

use super::*;

/// A proposal and the world its session belongs to.
async fn load_proposal_with_world(
    conn: &mut PgConnection,
    proposal_id: Uuid,
) -> GraphQLResult<(GenieTradeProposal, Uuid)> {
    let row = sqlx::query!(
        "SELECT p.id, p.session_id, p.from_actor_id, p.from_resource_type, p.from_quantity,
                p.to_actor_id, p.to_resource_type, p.to_quantity, p.status, p.created_by,
                p.created_at, p.updated_at, s.world_id
         FROM world_genie_trade_proposals p
         JOIN world_genie_sessions s ON s.id = p.session_id
         WHERE p.id = $1 LIMIT 1",
        proposal_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Trade proposal not found"))?;
    Ok((
        GenieTradeProposal {
            id: row.id,
            session_id: row.session_id,
            from_actor_id: row.from_actor_id,
            from_resource_type: row.from_resource_type,
            from_quantity: row.from_quantity,
            to_actor_id: row.to_actor_id,
            to_resource_type: row.to_resource_type,
            to_quantity: row.to_quantity,
            status: row.status,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
        },
        row.world_id,
    ))
}

/// The world a session belongs to.
async fn world_of_session(conn: &mut PgConnection, session_id: Uuid) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT world_id FROM world_genie_sessions WHERE id = $1 LIMIT 1",
        session_id
    )
    .fetch_one(&mut *conn)
    .await
}

// ============================================================================
// proposeResourceTrade / acceptResourceTrade (T034) — two-party consent
// ============================================================================

#[allow(clippy::too_many_arguments)]
pub async fn propose_resource_trade_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    session_id: Uuid,
    from_actor_id: Uuid,
    from_resource_type: String,
    from_quantity: i32,
    to_actor_id: Uuid,
    to_resource_type: String,
    to_quantity: i32,
) -> GraphQLResult<GraphQLGenieTradeProposal> {
    if from_actor_id == to_actor_id {
        return Err(Error::new("Cannot propose a trade with yourself"));
    }
    if from_quantity <= 0 || to_quantity <= 0 {
        return Err(Error::new("Trade quantities must be greater than zero"));
    }

    let world_id = require_member_of_session_world(state, user_id, session_id).await?;

    // Callable by either named party (research.md R8).
    let controls_from = caller_controls_actor(state, user_id, is_admin, from_actor_id).await?;
    let controls_to = caller_controls_actor(state, user_id, is_admin, to_actor_id).await?;
    if !controls_from && !controls_to {
        return Err(Error::new(
            "You must control one of the two parties to propose this trade",
        ));
    }
    let mut conn = acquire(state).await?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let proposal = sqlx::query_as!(
        GenieTradeProposal,
        "INSERT INTO world_genie_trade_proposals
             (session_id, from_actor_id, from_resource_type, from_quantity,
              to_actor_id, to_resource_type, to_quantity, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING id, session_id, from_actor_id, from_resource_type, from_quantity,
                   to_actor_id, to_resource_type, to_quantity, status, created_by,
                   created_at, updated_at",
        session_id,
        from_actor_id,
        from_resource_type,
        from_quantity,
        to_actor_id,
        to_resource_type,
        to_quantity,
        user_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to propose trade: {e}")))?;

    let _ = record_world_event_pg(
        &mut conn,
        world_id,
        EVENT_CODE_GENIE_SESSION_STATE,
        Some(serde_json::json!({
            "kind": "resource_trade",
            "session_id": session_id,
            "action": "proposed",
            "proposal_id": proposal.id,
            "from_actor_id": from_actor_id,
            "to_actor_id": to_actor_id,
        })),
        user_id,
    )
    .await;

    Ok(GraphQLGenieTradeProposal::from(proposal))
}

pub async fn accept_resource_trade_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    proposal_id: Uuid,
) -> GraphQLResult<Vec<GraphQLGenieResourceHolding>> {
    let mut conn = acquire(state).await?;
    let (proposal, world_id) = load_proposal_with_world(&mut conn, proposal_id).await?;

    if proposal.status != "pending" {
        return Err(Error::new("This trade proposal is no longer pending"));
    }
    // Caller must control the counterpart actor — either side, since
    // `proposeResourceTrade` doesn't record which side literally clicked
    // "propose", only who authored it (`created_by`); requiring the
    // accepter to control one of the two named actors (and not be the
    // proposer, checked below) enforces "the OTHER party" from
    // contracts/genie-session-loop.md.
    let controls_from =
        caller_controls_actor_on(&mut conn, user_id, is_admin, proposal.from_actor_id).await?;
    let controls_to =
        caller_controls_actor_on(&mut conn, user_id, is_admin, proposal.to_actor_id).await?;
    if !controls_from && !controls_to {
        return Err(Error::new("You are not a party to this trade"));
    }
    // Between the two checks, so a paused world refuses both parties alike:
    // the proposer is a party too, and learns only that play is paused.
    refuse_if_paused_pg(&mut conn, world_id).await?;
    // The proposer can never accept their own proposal (research.md R8).
    if proposal.created_by == user_id {
        return Err(Error::new("You cannot accept your own trade proposal"));
    }

    let holdings = async {
        let mut tx = conn.begin().await?;
        let from_current = load_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.from_actor_id,
            &proposal.from_resource_type,
        )
        .await
        .map_err(TxError::Msg)?;
        if from_current < proposal.from_quantity {
            return Err(TxError::Msg(
                "The proposing party no longer holds enough to complete this trade".to_string(),
            ));
        }
        let to_current = load_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.to_actor_id,
            &proposal.to_resource_type,
        )
        .await
        .map_err(TxError::Msg)?;
        if to_current < proposal.to_quantity {
            return Err(TxError::Msg(
                "The counterpart no longer holds enough to complete this trade".to_string(),
            ));
        }

        let from_after = set_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.from_actor_id,
            &proposal.from_resource_type,
            from_current - proposal.from_quantity,
        )
        .await
        .map_err(TxError::Msg)?;
        let from_gains_base = load_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.from_actor_id,
            &proposal.to_resource_type,
        )
        .await
        .map_err(TxError::Msg)?;
        let from_gains = set_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.from_actor_id,
            &proposal.to_resource_type,
            from_gains_base + proposal.to_quantity,
        )
        .await
        .map_err(TxError::Msg)?;

        let to_after = set_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.to_actor_id,
            &proposal.to_resource_type,
            to_current - proposal.to_quantity,
        )
        .await
        .map_err(TxError::Msg)?;
        let to_gains_base = load_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.to_actor_id,
            &proposal.from_resource_type,
        )
        .await
        .map_err(TxError::Msg)?;
        let to_gains = set_holding_quantity(
            &mut tx,
            proposal.session_id,
            proposal.to_actor_id,
            &proposal.from_resource_type,
            to_gains_base + proposal.from_quantity,
        )
        .await
        .map_err(TxError::Msg)?;

        sqlx::query!(
            "UPDATE world_genie_trade_proposals SET status = 'accepted', updated_at = $2
             WHERE id = $1",
            proposal_id,
            Utc::now().naive_utc()
        )
        .execute(&mut *tx)
        .await?;

        let trade_world_id = world_of_session(&mut tx, proposal.session_id).await?;

        let _ = record_world_event_pg(
            &mut tx,
            trade_world_id,
            EVENT_CODE_GENIE_SESSION_STATE,
            Some(serde_json::json!({
                "kind": "resource_trade",
                "session_id": proposal.session_id,
                "action": "accepted",
                "proposal_id": proposal.id,
                "from_actor_id": proposal.from_actor_id,
                "to_actor_id": proposal.to_actor_id,
            })),
            user_id,
        )
        .await;

        tx.commit().await?;
        Ok(vec![from_after, from_gains, to_after, to_gains])
    }
    .await
    .map_err(|e: TxError| Error::new(String::from(e)))?;

    // Return just the final holdings for the two parties (one row per
    // resource type touched — a party's own resource_type row and the
    // counterpart's resource_type row it now also holds).
    Ok(holdings
        .into_iter()
        .map(GraphQLGenieResourceHolding::from)
        .collect())
}

/// Spec 019: the counterpart declines a still-pending proposal — no
/// holdings change, just a status flip to `"rejected"` (the table's
/// CHECK constraint already allowed this value; it was simply never set
/// by any mutation) — mirrors accept_resource_trade_impl's authorization
/// exactly: not the proposer, must control one of the two named actors —
/// so the proposer isn't left waiting on a trade nobody will ever accept.
pub async fn decline_resource_trade_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    proposal_id: Uuid,
) -> GraphQLResult<GraphQLGenieTradeProposal> {
    let mut conn = acquire(state).await?;
    let (proposal, world_id) = load_proposal_with_world(&mut conn, proposal_id).await?;

    if proposal.status != "pending" {
        return Err(Error::new("This trade proposal is no longer pending"));
    }
    let controls_from =
        caller_controls_actor_on(&mut conn, user_id, is_admin, proposal.from_actor_id).await?;
    let controls_to =
        caller_controls_actor_on(&mut conn, user_id, is_admin, proposal.to_actor_id).await?;
    if !controls_from && !controls_to {
        return Err(Error::new("You are not a party to this trade"));
    }
    refuse_if_paused_pg(&mut conn, world_id).await?;
    if proposal.created_by == user_id {
        return Err(Error::new("You cannot decline your own trade proposal"));
    }

    let updated = async {
        let mut tx = conn.begin().await?;
        let now = Utc::now().naive_utc();
        let updated = sqlx::query_as!(
            GenieTradeProposal,
            "UPDATE world_genie_trade_proposals SET status = 'rejected', updated_at = $2
             WHERE id = $1
             RETURNING id, session_id, from_actor_id, from_resource_type, from_quantity,
                       to_actor_id, to_resource_type, to_quantity, status, created_by,
                       created_at, updated_at",
            proposal_id,
            now
        )
        .fetch_one(&mut *tx)
        .await?;

        let trade_world_id = world_of_session(&mut tx, updated.session_id).await?;

        let _ = record_world_event_pg(
            &mut tx,
            trade_world_id,
            EVENT_CODE_GENIE_SESSION_STATE,
            Some(serde_json::json!({
                "kind": "resource_trade",
                "session_id": updated.session_id,
                "action": "rejected",
                "proposal_id": updated.id,
                "from_actor_id": updated.from_actor_id,
                "to_actor_id": updated.to_actor_id,
            })),
            user_id,
        )
        .await;

        tx.commit().await?;
        Ok::<_, sqlx::Error>(updated)
    }
    .await
    .map_err(|e| Error::new(format!("Failed to decline trade: {e}")))?;

    Ok(GraphQLGenieTradeProposal::from(updated))
}

// ============================================================================
// spendResourceOnPuzzleClock (T035) — self-spend, no counterpart consent
// ============================================================================

pub async fn spend_resource_on_puzzle_clock_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    clock_id: Uuid,
    actor_id: Uuid,
    resource_type: String,
    quantity: i32,
) -> GraphQLResult<GraphQLGeniePuzzleClock> {
    if quantity <= 0 {
        return Err(Error::new("quantity must be greater than zero"));
    }
    require_caller_controls_actor(state, user_id, is_admin, actor_id).await?;

    let mut conn = acquire(state).await?;
    let clock = load_puzzle_clock_row(&mut conn, clock_id)
        .await
        .map_err(Error::new)?;
    let session = load_session_row(&mut conn, clock.session_id)
        .await
        .map_err(Error::new)?;
    refuse_if_paused_pg(&mut conn, session.world_id).await?;

    if session.status != "active" {
        return Err(Error::new("This Genie session has already concluded"));
    }
    if clock.resolved_at.is_some() {
        return Err(Error::new("This Puzzle Clock has already resolved"));
    }

    let world_id = session.world_id;
    let session_id = session.id;

    let updated_clock = async {
        let mut tx = conn.begin().await?;
        let current_qty = load_holding_quantity(&mut tx, session_id, actor_id, &resource_type)
            .await
            .map_err(TxError::Msg)?;
        if current_qty < quantity {
            return Err(TxError::Msg(
                "You do not hold enough of this resource".to_string(),
            ));
        }
        set_holding_quantity(
            &mut tx,
            session_id,
            actor_id,
            &resource_type,
            current_qty - quantity,
        )
        .await
        .map_err(TxError::Msg)?;

        let now = Utc::now().naive_utc();
        // One resource spent advances the clock by one segment
        // (data-model.md/contracts/genie-session-loop.md leave the
        // exact resource-to-segment ratio to game-balance content
        // decisions; 1:1 is the simplest structurally-valid choice).
        let new_segments = (clock.segments_current + quantity).clamp(0, clock.segments_max);
        let resolves_now = new_segments >= clock.segments_max;
        let resolved_at = if resolves_now { Some(now) } else { None };

        let updated_clock = sqlx::query_as!(
            GeniePuzzleClock,
            "UPDATE world_genie_puzzle_clocks
             SET segments_current = $2, resolved_at = $3, updated_at = $4
             WHERE id = $1
             RETURNING id, session_id, label, segments_current, segments_max, resolved_at,
                       created_at, updated_at",
            clock_id,
            new_segments,
            resolved_at,
            now
        )
        .fetch_one(&mut *tx)
        .await?;

        let mut session_status_for_event = session.status.clone();
        if resolves_now {
            let all_clocks = puzzle_clocks_of_session(&mut tx, session_id).await?;
            if all_puzzle_clocks_resolved(&all_clocks) {
                mark_session_won(&mut tx, session_id, now).await?;
                session_status_for_event = "won".to_string();
            }
        }

        let _ = record_world_event_pg(
            &mut tx,
            world_id,
            EVENT_CODE_GENIE_SESSION_STATE,
            Some(serde_json::json!({
                "kind": "puzzle_clock",
                "session_id": session_id,
                "clock_id": updated_clock.id,
                "segments_current": updated_clock.segments_current,
                "segments_max": updated_clock.segments_max,
                "resolved": updated_clock.resolved_at.is_some(),
                "session_status": session_status_for_event,
                "spent_by_actor_id": actor_id,
                "spent_quantity": quantity,
            })),
            user_id,
        )
        .await;

        tx.commit().await?;
        Ok(updated_clock)
    }
    .await
    .map_err(|e: TxError| Error::new(String::from(e)))?;

    Ok(GraphQLGeniePuzzleClock::from(updated_clock))
}
