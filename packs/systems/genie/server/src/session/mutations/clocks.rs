//! Starting a session, and the three clocks that run inside it: the Wish
//! Pool, the Doom Clock, and Puzzle Clocks with their rewards.

use super::*;

// ============================================================================
// startGenieSession (see module doc comment — an addition beyond the
// contract, the missing prerequisite step for everything else here)
// ============================================================================

#[derive(InputObject, Debug, Clone)]
pub struct StartGenieSessionInput {
    pub world_id: Uuid,
    pub doom_clock_max: i32,
}

pub async fn start_genie_session_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: StartGenieSessionInput,
) -> GraphQLResult<GraphQLGenieSession> {
    if !is_dm_of_world(state, user_id, is_admin, input.world_id).await? {
        return Err(Error::new("Only the GM may start a Genie session"));
    }
    let mut conn = acquire(state).await?;
    refuse_if_paused_pg(&mut conn, input.world_id).await?;
    if input.doom_clock_max <= 0 {
        return Err(Error::new("doomClockMax must be greater than zero"));
    }

    let world_id = input.world_id;
    let doom_clock_max = input.doom_clock_max;

    let session = async {
        // At most one active session per world, enforced here because
        // nothing else enforces it and the rest of this module assumes it.
        //
        // `genieSession(worldId)` returns the *newest* active session
        // (`queries/genie_session.rs` — `order(created_at.desc()).first()`),
        // and creating a Genie world already starts one (`graphql.rs`,
        // `is_genie_world`). So an unguarded insert left a world holding two
        // live sessions, and concluding the newer one silently resurfaced the
        // older: the Doom Clock a GM had just filled was replaced on screen by
        // an untouched clock from a session nobody knew existed, with the
        // "Session lost" banner never appearing. The carryover query below
        // already assumes this invariant — it looks for the most recent
        // *non-active* session to copy holdings from, which only means
        // anything if a new session begins after the last one ended.
        let active_exists = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                 SELECT 1 FROM world_genie_sessions WHERE world_id = $1 AND status = 'active'
               ) AS "exists!""#,
            world_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| format!("Failed to check for an active session: {e}"))?;
        if active_exists {
            return Err(
                "This world already has an active Genie session. Conclude it before \
                 starting another."
                    .to_string(),
            );
        }

        // FR-003 (research.md R1): per-world GM setting. When enabled,
        // copy every character's ending holdings from the most recently
        // concluded session (by created_at) into the new session before
        // returning — "the rope doesn't disappear." When disabled
        // (default), holdings simply start empty, same as before this
        // spec.
        let carryover_enabled = sqlx::query_scalar!(
            "SELECT genie_resource_carryover_enabled FROM worlds WHERE id = $1 LIMIT 1",
            world_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| format!("Failed to load world: {e}"))?;

        let prior_holdings: Vec<GenieResourceHolding> = if carryover_enabled {
            let prior_session_id = sqlx::query_scalar!(
                "SELECT id FROM world_genie_sessions
                 WHERE world_id = $1 AND status <> 'active'
                 ORDER BY created_at DESC LIMIT 1",
                world_id
            )
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| format!("Failed to load prior session: {e}"))?;

            match prior_session_id {
                Some(prior_id) => sqlx::query_as!(
                    GenieResourceHolding,
                    "SELECT id, session_id, actor_id, resource_type, quantity, created_at,
                            updated_at
                     FROM world_genie_resource_holdings WHERE session_id = $1",
                    prior_id
                )
                .fetch_all(&mut *conn)
                .await
                .map_err(|e| format!("Failed to load prior holdings: {e}"))?,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let session = sqlx::query_as!(
            GenieSession,
            "INSERT INTO world_genie_sessions (world_id, doom_clock_max, created_by)
             VALUES ($1, $2, $3)
             RETURNING id, world_id, wishes_remaining, doom_clock_current, doom_clock_max,
                       status, created_by, created_at, updated_at",
            world_id,
            doom_clock_max,
            user_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| format!("Failed to start session: {e}"))?;

        for holding in &prior_holdings {
            set_holding_quantity(
                &mut conn,
                session.id,
                holding.actor_id,
                &holding.resource_type,
                holding.quantity,
            )
            .await
            .map_err(|e| format!("Failed to carry over holding: {e}"))?;
        }

        let _ = record_world_event_pg(
            &mut conn,
            world_id,
            EVENT_CODE_GENIE_SESSION_STATE,
            Some(serde_json::json!({
                "kind": "wish_pool",
                "session_id": session.id,
                "action": "session_started",
                "wishes_remaining": session.wishes_remaining,
                "carried_over_holdings": prior_holdings.len(),
            })),
            user_id,
        )
        .await;

        Ok::<_, String>(session)
    }
    .await
    .map_err(Error::new)?;

    Ok(build_graphql_session(session, Vec::new()))
}

// ============================================================================
// grantSessionResource (spec 020, FR-001) — GM-only direct grant, the
// bootstrapping fix: the only way a Session Resource holding could
// previously come to exist was a trade or a Puzzle Clock spend, both of
// which require holdings to already exist.
// ============================================================================

pub async fn grant_session_resource_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    session_id: Uuid,
    actor_id: Uuid,
    resource_type: String,
    amount: i32,
) -> GraphQLResult<GraphQLGenieResourceHolding> {
    if amount <= 0 {
        return Err(Error::new("amount must be greater than zero"));
    }

    let mut conn = acquire(state).await?;
    let session = load_session_row(&mut conn, session_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, session.world_id).await {
        return Err(Error::new("Only the GM may grant Session Resources"));
    }
    refuse_if_paused_pg(&mut conn, session.world_id).await?;
    if session.status != "active" {
        return Err(Error::new(
            "Start a session first — there is no active Genie session for this world",
        ));
    }

    let world_id = session.world_id;

    let holding = async {
        let mut tx = conn.begin().await?;
        let current = load_holding_quantity(&mut tx, session_id, actor_id, &resource_type)
            .await
            .map_err(TxError::Msg)?;
        let updated = set_holding_quantity(
            &mut tx,
            session_id,
            actor_id,
            &resource_type,
            current + amount,
        )
        .await
        .map_err(TxError::Msg)?;

        let _ = record_world_event_pg(
            &mut tx,
            world_id,
            EVENT_CODE_GENIE_SESSION_STATE,
            Some(serde_json::json!({
                "kind": "resource_grant",
                "session_id": session_id,
                "actor_id": actor_id,
                "resource_type": updated.resource_type,
                "quantity": updated.quantity,
                "amount_granted": amount,
            })),
            user_id,
        )
        .await;

        tx.commit().await?;
        Ok::<_, TxError>(updated)
    }
    .await
    .map_err(|e| Error::new(String::from(e)))?;

    Ok(GraphQLGenieResourceHolding::from(holding))
}

// ============================================================================
// spendWish (T032) — GM-only
// ============================================================================

pub async fn spend_wish_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    session_id: Uuid,
    narrative_effect: String,
) -> GraphQLResult<GraphQLGenieSession> {
    let mut conn = acquire(state).await?;
    let session = load_session_row(&mut conn, session_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, session.world_id).await {
        return Err(Error::new("Only the GM may spend a wish"));
    }
    refuse_if_paused_pg(&mut conn, session.world_id).await?;
    if session.wishes_remaining <= 0 {
        return Err(Error::new("No wishes remaining in the Session Wish Pool"));
    }
    if narrative_effect.trim().is_empty() {
        return Err(Error::new("narrativeEffect must not be empty (FR-014)"));
    }

    let world_id = session.world_id;
    let new_wishes = session.wishes_remaining - 1;

    let now = Utc::now().naive_utc();
    let updated = sqlx::query_as!(
        GenieSession,
        "UPDATE world_genie_sessions SET wishes_remaining = $2, updated_at = $3
         WHERE id = $1
         RETURNING id, world_id, wishes_remaining, doom_clock_current, doom_clock_max,
                   status, created_by, created_at, updated_at",
        session_id,
        new_wishes,
        now
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to spend wish: {e}")))?;

    let _ = record_world_event_pg(
        &mut conn,
        world_id,
        EVENT_CODE_GENIE_SESSION_STATE,
        Some(serde_json::json!({
            "kind": "wish_pool",
            "session_id": session_id,
            "action": "wish_spent",
            "wishes_remaining": updated.wishes_remaining,
            "narrative_effect": narrative_effect,
        })),
        user_id,
    )
    .await;

    let clocks = load_puzzle_clocks_for_session(&mut conn, session_id)
        .await
        .map_err(Error::new)?;

    Ok(build_graphql_session(updated, clocks))
}

// ============================================================================
// advanceDoomClock (T032/T033) — GM-only; loss check per FR-016
// ============================================================================

pub async fn advance_doom_clock_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    session_id: Uuid,
    delta: i32,
) -> GraphQLResult<GraphQLGenieSession> {
    let mut conn = acquire(state).await?;
    let session = load_session_row(&mut conn, session_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, session.world_id).await {
        return Err(Error::new("Only the GM may advance the Doom Clock"));
    }
    refuse_if_paused_pg(&mut conn, session.world_id).await?;
    if session.status != "active" {
        return Err(Error::new("This Genie session has already concluded"));
    }

    let world_id = session.world_id;
    let new_current = (session.doom_clock_current + delta).clamp(0, session.doom_clock_max);
    // FR-016: filling the Doom Clock completely, while the session is
    // still active (checked above — a same-action Puzzle Clock win takes
    // precedence per spec.md's Edge Cases, since that would have already
    // flipped status away from 'active' in its own prior mutation),
    // triggers the loss condition.
    let just_lost = new_current >= session.doom_clock_max;

    let now = Utc::now().naive_utc();
    let new_status = if just_lost { "lost" } else { "active" };
    let updated = sqlx::query_as!(
        GenieSession,
        "UPDATE world_genie_sessions
         SET doom_clock_current = $2, status = $3, updated_at = $4
         WHERE id = $1
         RETURNING id, world_id, wishes_remaining, doom_clock_current, doom_clock_max,
                   status, created_by, created_at, updated_at",
        session_id,
        new_current,
        new_status,
        now
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to advance Doom Clock: {e}")))?;

    let _ = record_world_event_pg(
        &mut conn,
        world_id,
        EVENT_CODE_GENIE_SESSION_STATE,
        Some(serde_json::json!({
            "kind": "doom_clock",
            "session_id": session_id,
            "doom_clock_current": updated.doom_clock_current,
            "doom_clock_max": updated.doom_clock_max,
            "session_status": updated.status,
        })),
        user_id,
    )
    .await;

    let clocks = load_puzzle_clocks_for_session(&mut conn, session_id)
        .await
        .map_err(Error::new)?;

    Ok(build_graphql_session(updated, clocks))
}

// ============================================================================
// createPuzzleClock (T032) — GM-only
// ============================================================================

pub async fn create_puzzle_clock_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    session_id: Uuid,
    label: String,
    segments_max: i32,
) -> GraphQLResult<GraphQLGeniePuzzleClock> {
    if label.trim().is_empty() {
        return Err(Error::new("label must not be empty"));
    }
    if segments_max <= 0 {
        return Err(Error::new("segmentsMax must be greater than zero"));
    }

    let mut conn = acquire(state).await?;
    let session = load_session_row(&mut conn, session_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, session.world_id).await {
        return Err(Error::new("Only the GM may create a Puzzle Clock"));
    }
    refuse_if_paused_pg(&mut conn, session.world_id).await?;

    let world_id = session.world_id;

    let clock = sqlx::query_as!(
        GeniePuzzleClock,
        "INSERT INTO world_genie_puzzle_clocks (session_id, label, segments_max)
         VALUES ($1, $2, $3)
         RETURNING id, session_id, label, segments_current, segments_max, resolved_at,
                   created_at, updated_at",
        session_id,
        label,
        segments_max
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to create Puzzle Clock: {e}")))?;

    let _ = record_world_event_pg(
        &mut conn,
        world_id,
        EVENT_CODE_GENIE_SESSION_STATE,
        Some(serde_json::json!({
            "kind": "puzzle_clock",
            "session_id": session_id,
            "action": "created",
            "clock_id": clock.id,
            "label": clock.label,
            "segments_current": clock.segments_current,
            "segments_max": clock.segments_max,
        })),
        user_id,
    )
    .await;

    Ok(GraphQLGeniePuzzleClock::from(clock))
}

// ============================================================================
// advancePuzzleClock (T032/T033) — GM-only; win check per FR-016
// ============================================================================

/// Spec 020 (research.md R4, FR-006/FR-006a): grants every configured
/// reward row for `clock_id` whose `trigger_segment` falls in
/// `(old_segments, new_segments]` and whose `granted_at` is still NULL
/// (the "exactly once" guard), inside the caller's already-open
/// transaction. `actor_id` is the optional actor to credit for
/// `"triggering_actor"`-mode rows (FR-006a); when `None`, those rows
/// fall back to the same whole-party split every `"whole_party"` row
/// uses. Returns the number of reward rows granted (for the `world_events`
/// payload's `rewards_granted` field). `acting_user_id` is the GM whose
/// clock advance triggered the grant — the person accountable for the
/// inventory rows it writes.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn grant_puzzle_clock_rewards(
    conn: &mut PgConnection,
    clock_id: Uuid,
    world_id: Uuid,
    session_id: Uuid,
    old_segments: i32,
    new_segments: i32,
    actor_id: Option<Uuid>,
    acting_user_id: Uuid,
) -> Result<i32, TxError> {
    let due_rewards = sqlx::query_as!(
        GeniePuzzleClockReward,
        "SELECT id, clock_id, trigger_segment, reward_resource_type, reward_resource_amount,
                reward_item_id, reward_item_quantity, recipient_mode, granted_at, created_by,
                created_at
         FROM world_genie_puzzle_clock_rewards
         WHERE clock_id = $1 AND granted_at IS NULL
           AND trigger_segment > $2 AND trigger_segment <= $3",
        clock_id,
        old_segments,
        new_segments
    )
    .fetch_all(&mut *conn)
    .await?;

    if due_rewards.is_empty() {
        return Ok(0);
    }

    // "Whole party" = every non-NPC actor in this clock's world — the
    // same definition the client's useGenieSession.ts already applies
    // locally when it computes partyMembers.
    let party_member_ids: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM world_actors WHERE world_id = $1 AND is_npc = false ORDER BY id ASC",
        world_id
    )
    .fetch_all(&mut *conn)
    .await?;

    let now = Utc::now().naive_utc();

    for reward in &due_rewards {
        let recipients: Vec<Uuid> = if reward.recipient_mode == "triggering_actor" {
            match actor_id {
                Some(id) => vec![id],
                // FR-006a fallback: no actor attributed on this advance —
                // treat exactly like a whole_party row rather than
                // failing or crediting no one.
                None => party_member_ids.clone(),
            }
        } else {
            party_member_ids.clone()
        };

        if !recipients.is_empty() {
            if let (Some(resource_type), Some(amount)) =
                (&reward.reward_resource_type, reward.reward_resource_amount)
            {
                // Split as evenly as possible; any remainder goes to the
                // first recipients (by id order) so the full configured
                // amount is always granted, never lost to rounding.
                let base_share = amount / recipients.len() as i32;
                let remainder = amount % recipients.len() as i32;
                for (idx, recipient_id) in recipients.iter().enumerate() {
                    let share = base_share + if (idx as i32) < remainder { 1 } else { 0 };
                    if share <= 0 {
                        continue;
                    }
                    let current =
                        load_holding_quantity(conn, session_id, *recipient_id, resource_type)
                            .await
                            .map_err(TxError::Msg)?;
                    set_holding_quantity(
                        conn,
                        session_id,
                        *recipient_id,
                        resource_type,
                        current + share,
                    )
                    .await
                    .map_err(TxError::Msg)?;
                }
            } else if let (Some(item_id), Some(quantity)) =
                (reward.reward_item_id, reward.reward_item_quantity)
            {
                // Item rewards aren't divisible — every recipient gets
                // the full configured quantity (a "whole_party" item
                // reward means "everyone gets one," not "split one item
                // between everyone").
                for recipient_id in &recipients {
                    grant_item_to_actor_in_tx(
                        conn,
                        *recipient_id,
                        item_id,
                        quantity,
                        acting_user_id,
                    )
                    .await?;
                }
            }
        }

        sqlx::query!(
            "UPDATE world_genie_puzzle_clock_rewards SET granted_at = $2 WHERE id = $1",
            reward.id,
            now
        )
        .execute(&mut *conn)
        .await?;
    }

    Ok(due_rewards.len() as i32)
}

/// Upsert of one item into an actor's inventory, for use inside an
/// already-open transaction (mirrors `add_item_to_inventory_impl`'s
/// upsert query — that function owns its own connection and can't be
/// called from inside this transaction, so the core upsert is duplicated
/// here rather than reused). `acting_user_id` is attributed as `created_by`
/// on a new row and `updated_by` on every write, matching
/// `upsert_inventory_entry`.
pub(crate) async fn grant_item_to_actor_in_tx(
    conn: &mut PgConnection,
    actor_id: Uuid,
    item_id: Uuid,
    quantity: i32,
    acting_user_id: Uuid,
) -> Result<(), sqlx::Error> {
    let item_name = sqlx::query_scalar!(
        "SELECT name FROM world_items WHERE id = $1 LIMIT 1",
        item_id
    )
    .fetch_one(&mut *conn)
    .await?;

    // created_by stays with whoever first stocked the row.
    sqlx::query!(
        "INSERT INTO world_actor_inventory
             (actor_id, item_id, item_name_snapshot, quantity, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (actor_id, item_id) DO UPDATE SET
             quantity = world_actor_inventory.quantity + $4,
             item_name_snapshot = EXCLUDED.item_name_snapshot,
             updated_at = $6,
             updated_by = EXCLUDED.updated_by",
        actor_id,
        item_id,
        item_name,
        quantity,
        acting_user_id,
        Utc::now().naive_utc()
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn advance_puzzle_clock_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    clock_id: Uuid,
    delta: i32,
    actor_id: Option<Uuid>,
) -> GraphQLResult<GraphQLGeniePuzzleClock> {
    let mut conn = acquire(state).await?;
    let clock = load_puzzle_clock_row(&mut conn, clock_id)
        .await
        .map_err(Error::new)?;
    let session = load_session_row(&mut conn, clock.session_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, session.world_id).await {
        return Err(Error::new("Only the GM may advance a Puzzle Clock"));
    }
    refuse_if_paused_pg(&mut conn, session.world_id).await?;
    if session.status != "active" {
        return Err(Error::new("This Genie session has already concluded"));
    }
    if clock.resolved_at.is_some() {
        return Err(Error::new("This Puzzle Clock has already resolved"));
    }

    let world_id = session.world_id;
    let session_id = session.id;
    let new_segments = (clock.segments_current + delta).clamp(0, clock.segments_max);
    let resolves_now = new_segments >= clock.segments_max;

    let old_segments = clock.segments_current;
    let updated_clock = async {
        let mut tx = conn.begin().await?;
        let now = Utc::now().naive_utc();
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

        // FR-016 win check: only relevant when this advance just
        // resolved the clock — an unresolved clock can't complete
        // "every active Puzzle Clock resolved".
        let mut session_status_for_event = session.status.clone();
        if resolves_now {
            let all_clocks = puzzle_clocks_of_session(&mut tx, session_id).await?;
            if all_puzzle_clocks_resolved(&all_clocks) {
                mark_session_won(&mut tx, session_id, now).await?;
                session_status_for_event = "won".to_string();
            }
        }

        // FR-006/FR-006a: grant any reward rows newly crossed by this
        // advance, exactly once each, in this same transaction.
        let rewards_granted = grant_puzzle_clock_rewards(
            &mut tx,
            clock_id,
            world_id,
            session_id,
            old_segments,
            new_segments,
            actor_id,
            user_id,
        )
        .await?;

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
            })),
            user_id,
        )
        .await;

        if rewards_granted > 0 {
            let _ = record_world_event_pg(
                &mut tx,
                world_id,
                EVENT_CODE_GENIE_SESSION_STATE,
                Some(serde_json::json!({
                    "kind": "clock_reward",
                    "session_id": session_id,
                    "clock_id": updated_clock.id,
                    "actor_id": actor_id,
                    "rewards_granted": rewards_granted,
                })),
                user_id,
            )
            .await;
        }

        tx.commit().await?;
        Ok::<_, TxError>(updated_clock)
    }
    .await
    .map_err(|e| match e {
        TxError::Db(inner) => Error::new(format!("Failed to advance Puzzle Clock: {inner}")),
        TxError::Msg(msg) => Error::new(format!("Failed to advance Puzzle Clock: {msg}")),
    })?;

    Ok(GraphQLGeniePuzzleClock::from(updated_clock))
}

/// FR-016: every Puzzle Clock resolved, so the session is won.
pub(crate) async fn mark_session_won(
    conn: &mut PgConnection,
    session_id: Uuid,
    now: chrono::NaiveDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE world_genie_sessions SET status = 'won', updated_at = $2 WHERE id = $1",
        session_id,
        now
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ============================================================================
// configurePuzzleClockReward (spec 020, FR-006) — GM-only
// ============================================================================

#[allow(clippy::too_many_arguments)]
pub async fn configure_puzzle_clock_reward_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    clock_id: Uuid,
    trigger_segment: i32,
    reward_resource_type: Option<String>,
    reward_resource_amount: Option<i32>,
    reward_item_id: Option<Uuid>,
    reward_item_quantity: Option<i32>,
    recipient_mode: GenieRewardRecipientMode,
) -> GraphQLResult<GraphQLGeniePuzzleClockReward> {
    if trigger_segment <= 0 {
        return Err(Error::new("triggerSegment must be greater than zero"));
    }
    let is_resource_reward = reward_resource_type.is_some() && reward_resource_amount.is_some();
    let is_item_reward = reward_item_id.is_some() && reward_item_quantity.is_some();
    if is_resource_reward == is_item_reward {
        return Err(Error::new(
            "Exactly one of a resource reward or an item reward must be configured per entry",
        ));
    }

    let mut conn = acquire(state).await?;
    let clock = load_puzzle_clock_row(&mut conn, clock_id)
        .await
        .map_err(Error::new)?;
    let session = load_session_row(&mut conn, clock.session_id)
        .await
        .map_err(Error::new)?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, session.world_id).await {
        return Err(Error::new("Only the GM may configure Puzzle Clock rewards"));
    }
    refuse_if_paused_pg(&mut conn, session.world_id).await?;

    let reward = sqlx::query_as!(
        GeniePuzzleClockReward,
        "INSERT INTO world_genie_puzzle_clock_rewards
             (clock_id, trigger_segment, reward_resource_type, reward_resource_amount,
              reward_item_id, reward_item_quantity, recipient_mode, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING id, clock_id, trigger_segment, reward_resource_type, reward_resource_amount,
                   reward_item_id, reward_item_quantity, recipient_mode, granted_at, created_by,
                   created_at",
        clock_id,
        trigger_segment,
        reward_resource_type,
        reward_resource_amount,
        reward_item_id,
        reward_item_quantity,
        recipient_mode.as_db_str(),
        user_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to configure Puzzle Clock reward: {e}")))?;

    Ok(GraphQLGeniePuzzleClockReward::from(reward))
}
