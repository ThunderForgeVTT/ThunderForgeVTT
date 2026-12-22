//! GraphQL mutations for campaign invites and world membership (Phase 4.10)

use async_graphql::{Context, Error, ErrorExtensions, Result as GraphQLResult};
use chrono::Utc;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::auth::world_membership::{WorldMembershipError, require_world_member_pg};
use crate::auth_middleware::AuthenticatedUser;
use crate::db;
use crate::graphql::share_codes::generate_link_code;
use crate::models::{NewWorldInvite, NewWorldMember, WorldInvite};
use crate::play_pause::gate::{GateError, PlayPaused};
use crate::state::AppState;

// Event codes for world_events audit trail
/// A world link was made or changed (spec 088: revoking one too).
const EVENT_CODE_INVITE_CREATED: i32 = 2;
const EVENT_CODE_MEMBER_JOINED: i32 = 3;
const EVENT_CODE_MEMBER_ROLE_CHANGED: i32 = 4;
const EVENT_CODE_MEMBER_REMOVED: i32 = 5;

#[path = "mutations_invites_types.rs"]
pub mod types;
pub use types::*;

// ========== Helper Functions ==========

fn get_app_state(ctx: &Context<'_>) -> GraphQLResult<AppState> {
    ctx.data::<AppState>()
        .cloned()
        .map_err(|_| Error::new("Failed to get app state"))
}

fn get_authenticated_user(ctx: &Context<'_>) -> GraphQLResult<AuthenticatedUser> {
    ctx.data::<AuthenticatedUser>()
        .cloned()
        .map_err(|_| Error::new("Authentication required"))
}

/// Record a world event to the audit trail and trigger NOTIFY for real-time sync
async fn record_world_event(
    conn: &mut PgConnection,
    world_id: Uuid,
    event_code: i32,
    event_payload: Option<serde_json::Value>,
    user_id: Uuid,
) -> GraphQLResult<i64> {
    // Stamped by the database's clock at the moment of the insert: the
    // delivery cursor ages rows by that same clock, read in its poll
    // (`network/listener.rs`). Neither this host's clock nor `now()`, which
    // is when the transaction began.
    let event_id = sqlx::query_scalar!(
        "INSERT INTO world_events (world_id, event_code, token_event, schema_version,
             created_at, updated_at, created_by, updated_by)
         SELECT $1, $2, $3, 1, stamp.at, stamp.at, $4, $4
         FROM (SELECT clock_timestamp() AT TIME ZONE 'UTC' AS at) AS stamp
         RETURNING id",
        world_id,
        event_code,
        event_payload,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to record event: {}", e)))?;

    // Trigger pg_notify for backplane broadcast
    sqlx::query!(
        "SELECT pg_notify('world_events_channel', $1)",
        event_id.to_string()
    )
    .execute(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to notify: {}", e)))?;

    Ok(event_id)
}

/// [`crate::play_pause::gate::refuse_if_paused`] through sqlx (spec 109),
/// written here until the play-pause gate has a twin of its own: the same
/// read of the active pause, and the same fail-closed refusal.
pub(crate) async fn refuse_if_paused_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<(), GateError> {
    let paused_at = sqlx::query_scalar!(
        "SELECT paused_at FROM world_play_pauses
         WHERE world_id = $1 AND lifted_at IS NULL
         LIMIT 1",
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| GateError::Unreadable(e.to_string()))?;
    match paused_at {
        None => Ok(()),
        Some(paused_at) => Err(PlayPaused {
            world_id,
            paused_at,
        }
        .into()),
    }
}

// ========== Implementation (testable, no GraphQL Context) ==========

/// Generate a new invite code for a world (Owner/GM only). Extracted as a
/// free function (matching `queries/actor.rs`'s `_impl` convention) so
/// resolver tests can call it directly against `test_app_state()` without
/// constructing a full `async_graphql::Context`.
pub async fn generate_invite_code_impl(
    state: &AppState,
    user_id: Uuid,
    input: GenerateInviteCodeInput,
) -> GraphQLResult<WorldInvitePayload> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let world_id = input.world_id;
    // Spec 088 (FR-002): refused before anything is read or written.
    let (max_uses, expires_at) =
        link_options(input.max_uses, &input.expires_at, Utc::now()).map_err(Error::new)?;

    // Verify user is Owner/GM of the world. `require_world_member` (spec
    // 002, crates/thunderforge-server/src/auth/world_membership.rs) falls back to
    // `worlds.created_by` when no `world_members` row exists yet, which
    // is exactly the case for a world's own owner today (`create_world`
    // does not insert an owner row — see that function's own comment).
    // Previously this used a raw `world_members` lookup with no such
    // fallback, so a world's own owner could never generate an invite
    // for their own world (spec 003 found this live; spec 005 US4
    // fixes it here rather than by inserting a row in `create_world`,
    // reusing the already-built, already-tested compensating helper
    // instead of introducing a second authorization path).
    let role = require_world_member_pg(&mut conn, user_id, world_id)
        .await
        .map_err(|e| match e {
            WorldMembershipError::NotAMember => Error::new("User is not a member of this world"),
            WorldMembershipError::Database(msg) => Error::new(format!("Database error: {}", msg)),
        })?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    // Unrecognised strings resolve to no role and are refused. A Trusted
    // Player is refused too: inviting people is running the table.
    if !thunderforge_authz::Role::from_stored(&role)
        .is_some_and(thunderforge_authz::Role::runs_the_world)
    {
        return Err(Error::new("Only Owners and GMs can generate invite codes"));
    }

    // Generate invite code. `invite_id` (the row's primary key) stays a
    // v7 UUID for index locality, but the human-facing code MUST NOT be
    // derived from it: v7 UUIDs front-load a millisecond timestamp, so
    // taking the first 8 hex characters captures mostly that timestamp
    // — two invites created within the same millisecond (trivially
    // possible under any real concurrent load, and reliably reproduced
    // by this file's own rapid-succession e2e test, spec 005 US4)
    // collide on `world_invites_invite_code_key`. Deriving the code
    // from an independent, fully-random v4 UUID instead removes that
    // collision class entirely.
    // Spec 027 (T023, FR-006): the row's `id` stays v7 for index locality, but
    // the human-facing code comes from the shared generator — 20 characters
    // from an independent v4 UUID, up from the 8 taken here before. The full
    // reasoning, including the v7 collision this must never regress to, lives
    // in `graphql::share_codes`.
    let invite_id = Uuid::now_v7();
    let invite_code = generate_link_code();

    let now = Utc::now().naive_utc();

    let new_invite = NewWorldInvite {
        id: invite_id,
        world_id,
        invite_code: invite_code.clone(),
        max_uses,
        used_count: 0,
        expires_at,
        created_by: user_id,
        created_at: now,
        updated_at: now,
        revoked: false,
        rotated_from: None,
    };

    sqlx::query!(
        "INSERT INTO world_invites (id, world_id, invite_code, max_uses, used_count, expires_at,
             created_by, created_at, updated_at, revoked, rotated_from)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        new_invite.id,
        new_invite.world_id,
        new_invite.invite_code,
        new_invite.max_uses,
        new_invite.used_count,
        new_invite.expires_at,
        new_invite.created_by,
        new_invite.created_at,
        new_invite.updated_at,
        new_invite.revoked,
        new_invite.rotated_from,
    )
    .execute(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to create invite: {}", e)))?;

    // Record event for audit trail and real-time sync
    // Spec 088 (FR-001): every member of the world reads its events, so the
    // code itself is never in one. A player must not learn a link from the
    // stream that the players page refuses to show them.
    let event_payload = serde_json::json!({
        "invite_id": new_invite.id,
        "max_uses": new_invite.max_uses,
    });
    record_world_event(
        &mut conn,
        world_id,
        EVENT_CODE_INVITE_CREATED,
        Some(event_payload),
        user_id,
    )
    .await?;

    Ok(WorldInvitePayload {
        id: new_invite.id,
        world_id: new_invite.world_id,
        invite_code: new_invite.invite_code,
        max_uses: new_invite.max_uses,
        used_count: new_invite.used_count,
        expires_at: new_invite.expires_at.map(|dt| dt.to_string()),
        created_by: new_invite.created_by,
        created_at: new_invite.created_at.to_string(),
        updated_at: new_invite.updated_at.to_string(),
        state: derive_link_state(false, new_invite.expires_at, new_invite.max_uses, 0),
        remaining_uses: remaining_uses(new_invite.max_uses, 0),
        rotated_from: None,
        status: status_text(new_invite.max_uses, 0),
    })
}

/// Whether `user_id` already belongs to `world_id`: a `world_members` row,
/// or ownership through `worlds.created_by` (the owner has no members row).
/// An `Err` is the database's message.
pub(crate) async fn is_member_or_owner(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<bool, String> {
    match require_world_member_pg(conn, user_id, world_id).await {
        Ok(_) => Ok(true),
        Err(WorldMembershipError::NotAMember) => Ok(false),
        Err(WorldMembershipError::Database(message)) => Err(message),
    }
}

/// Why a join's transaction rolled back.
enum JoinRefused {
    /// No link matched the validity predicate: nothing was used.
    Unusable,
    /// The joiner already belongs to the world (the re-check under lock).
    AlreadyMember,
    /// The play-pause gate refused.
    Paused(GateError),
    /// Anything else, including the membership insert failing.
    Database(sqlx::Error),
    /// The membership re-check could not be read.
    Unreadable,
}

impl From<sqlx::Error> for JoinRefused {
    fn from(e: sqlx::Error) -> Self {
        JoinRefused::Database(e)
    }
}

/// Join a world using an invite code. Extracted as a free function for the
/// same reason as `generate_invite_code_impl` above.
pub async fn join_world_impl(
    state: &AppState,
    user_id: Uuid,
    input: JoinWorldInput,
) -> GraphQLResult<WorldMembershipPayload> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Spec 088 (FR-006): a code read aloud or retyped still finds its link.
    let submitted_code = crate::graphql::share_codes::normalize_link_code(&input.invite_code);

    // Spec 027 (T042, US4-2): the already-a-member check runs FIRST, before any
    // use is consumed. A player who clicks a link twice must not burn a use of
    // their GM's cap on the second click. It is also not a failure — it needs
    // its own message, and it requires a *valid* code, so it reveals nothing a
    // uniform response would have protected.
    //
    // "Member" includes the owner, who has no `world_members` row: ownership
    // is `worlds.created_by`. A GM opening their own link used to burn a use
    // and gain a Player row beside their ownership (owner's rule, 2026-10-09:
    // a use counts only when someone becomes a new member).
    let already_a_member = {
        let world_id = sqlx::query_scalar!(
            "SELECT world_id FROM world_invites WHERE invite_code = $1 LIMIT 1",
            submitted_code,
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| Error::new(format!("Database error: {}", e)))?;
        match world_id {
            Some(world_id) => is_member_or_owner(&mut conn, user_id, world_id)
                .await
                .map_err(|e| Error::new(format!("Database error: {}", e)))?,
            None => false,
        }
    };

    if already_a_member {
        return Err(already_member_refusal());
    }

    // Spec 027 (T019/T020, FR-011/FR-012): validate-and-consume atomically,
    // then create the membership in the same transaction.
    //
    // This replaces a read, an in-memory `is_valid()`, and a write-back of a
    // computed count. That sequence lost updates: two joins racing for the
    // last use both read `used_count = N`, both computed `N + 1`, and both
    // wrote it — admitting two members against one remaining use. Carrying the
    // whole validity predicate in the UPDATE's WHERE clause makes the check
    // and the increment one indivisible step.
    //
    // Zero rows updated means unusable. Spec 088 (FR-008) then reads the row
    // to say why: revoked, expired, used up or unknown.
    let joined: Result<NewWorldMember, JoinRefused> = async {
        let mut tx = conn.begin().await?;
        let now = Utc::now().naive_utc();

        // Spec 088 (FR-012): a NULL `max_uses` is no limit.
        let consumed = sqlx::query!(
            "UPDATE world_invites
             SET used_count = used_count + 1, updated_at = $2
             WHERE invite_code = $1
               AND revoked = false
               AND (expires_at IS NULL OR expires_at > $2)
               AND (max_uses IS NULL OR used_count < max_uses)
             RETURNING id, world_id",
            submitted_code,
            now,
        )
        .fetch_optional(&mut *tx)
        .await?;

        // No row matched the predicate: the link is unusable. Returning
        // drops the transaction, which rolls back, and the caller is told
        // why below.
        let Some(consumed) = consumed else {
            return Err(JoinRefused::Unusable);
        };
        let world_id = consumed.world_id;
        // Asked again now that the invite row is locked: a second join by
        // the same person, racing this one, has committed by the time this
        // statement runs, and must not count as a use (or report the link
        // as unavailable). Rolls the use back.
        if is_member_or_owner(&mut tx, user_id, world_id)
            .await
            .map_err(|_| JoinRefused::Unreadable)?
        {
            return Err(JoinRefused::AlreadyMember);
        }
        // Rolls the use back with it.
        refuse_if_paused_pg(&mut tx, world_id)
            .await
            .map_err(JoinRefused::Paused)?;

        let new_member = NewWorldMember {
            id: Uuid::now_v7(),
            world_id,
            user_id,
            role: "Player".to_string(),
            joined_at: now,
            created_at: now,
            updated_at: now,
        };

        // Inside the transaction: if this fails, the use is returned.
        sqlx::query!(
            "INSERT INTO world_members (id, world_id, user_id, role, joined_at, created_at,
                 updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            new_member.id,
            new_member.world_id,
            new_member.user_id,
            new_member.role,
            new_member.joined_at,
            new_member.created_at,
            new_member.updated_at,
        )
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(new_member)
    }
    .await;

    let new_member = match joined {
        Ok(new_member) => new_member,
        Err(JoinRefused::Unusable) => {
            return Err(link_refusal(
                link_state_of_on(&mut conn, submitted_code.clone()).await?,
            ));
        }
        // Already a member (the re-check above), or the unique (world_id,
        // user_id) row written by a concurrent join of the same person.
        // Either way the transaction rolled back and burned nothing.
        Err(JoinRefused::AlreadyMember) => return Err(already_member_refusal()),
        Err(JoinRefused::Database(e))
            if db::Failure::of(&e)
                == db::Failure::Unique(Some("world_members_world_id_user_id_key".to_owned())) =>
        {
            return Err(already_member_refusal());
        }
        Err(JoinRefused::Paused(refusal)) => return Err(refusal.into()),
        Err(JoinRefused::Database(_) | JoinRefused::Unreadable) => {
            return Err(Error::new(LINK_UNKNOWN_MESSAGE));
        }
    };

    let world_id = new_member.world_id;

    // Record event for audit trail and real-time sync. Deliberately outside
    // the transaction: a failure to announce the join must not undo it.
    //
    // The invite code is NOT included in the payload. It used to be, but that
    // put a live credential into an audit row readable by anyone who can read
    // world events — and now that a code can be rotated to contain a leak,
    // copying it into a second place defeats the point.
    let event_payload = serde_json::json!({
        "user_id": new_member.user_id,
        "role": new_member.role,
    });
    record_world_event(
        &mut conn,
        world_id,
        EVENT_CODE_MEMBER_JOINED,
        Some(event_payload),
        user_id,
    )
    .await?;
    // Spec 123 US8: the world's Discord channel hears who joined, when the
    // world posts joins.
    crate::discord::post_sources::member_joined(&mut conn, state, world_id, new_member.user_id)
        .await;

    Ok(WorldMembershipPayload {
        id: new_member.id,
        world_id: new_member.world_id,
        user_id: new_member.user_id,
        role: new_member.role,
        joined_at: new_member.joined_at.to_string(),
        created_at: new_member.created_at.to_string(),
        updated_at: new_member.updated_at.to_string(),
    })
}

/// Spec 088 (FR-008): the state of the link behind `code`, or `None` when
/// there is none. Read after a join admitted no one, to say why. Spec 027's
/// single message for every case is gone; the rate limit on `joinWorld` is
/// what keeps `LINK_UNKNOWN` from being a useful oracle.
pub(crate) async fn link_state_of(
    state: &AppState,
    code: String,
) -> GraphQLResult<Option<WorldAccessLinkState>> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    link_state_of_on(&mut conn, code).await
}

/// [`link_state_of`] on a connection the caller already holds: a join that
/// admitted no one still holds its own, and asking the pool for a second
/// one meanwhile waits on itself under load (spec 109 T043).
async fn link_state_of_on(
    conn: &mut sqlx::PgConnection,
    code: String,
) -> GraphQLResult<Option<WorldAccessLinkState>> {
    let row = sqlx::query_as!(
        WorldInvite,
        "SELECT id, world_id, invite_code, max_uses, used_count, expires_at, created_by,
                created_at, updated_at, revoked, rotated_from
         FROM world_invites
         WHERE invite_code = $1
         LIMIT 1",
        code,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Database error: {}", e)))?;
    Ok(row.map(|invite| {
        derive_link_state(
            invite.revoked,
            invite.expires_at,
            invite.max_uses,
            invite.used_count,
        )
    }))
}

/// Spec 088 (FR-008): not a failure of the link, and it uses nothing.
fn already_member_refusal() -> Error {
    Error::new(ALREADY_A_MEMBER_MESSAGE).extend_with(|_, ext| ext.set("code", "ALREADY_MEMBER"))
}

/// Distinct from the uniform failure on purpose: reaching this requires a
/// *valid* code, so it leaks nothing an attacker could not already establish,
/// and a player who clicks their own link twice deserves a message that tells
/// them what actually happened.
pub const ALREADY_A_MEMBER_MESSAGE: &str = "You are already a member of this world.";

/// Spec 027 (T021, FR-002): retire a link permanently, with no replacement.
///
/// Idempotent — revoking an already-revoked link succeeds and returns it
/// unchanged, so a double-click is not an error. Has no effect on anyone who
/// already joined (FR-005).
pub async fn revoke_invite_code_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    invite_id: Uuid,
) -> GraphQLResult<WorldInvitePayload> {
    let world_id = world_id_of_invite(state, invite_id).await?;
    require_dm_of_world(state, user_id, is_admin, world_id).await?;

    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;

    // Spec 088 (FR-004): the revoke is a world event too, so every list of
    // the world's links updates without a reload. Code 2 is "a link was made
    // or changed"; the payload never carries the code (FR-001).
    let mut tx = conn.begin().await?;
    let updated = sqlx::query_as!(
        WorldInvite,
        "UPDATE world_invites SET revoked = true, updated_at = $2
         WHERE id = $1
         RETURNING id, world_id, invite_code, max_uses, used_count, expires_at, created_by,
                   created_at, updated_at, revoked, rotated_from",
        invite_id,
        Utc::now().naive_utc(),
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| Error::new(format!("Failed to revoke invite: {}", e)))?;
    record_world_event(
        &mut tx,
        world_id,
        EVENT_CODE_INVITE_CREATED,
        Some(serde_json::json!({ "invite_id": invite_id, "revoked": true })),
        user_id,
    )
    .await?;
    tx.commit().await?;

    Ok(WorldInvitePayload::from_row(&updated))
}

/// Spec 027 (T022, FR-003/FR-004/FR-014): retire a link and issue its
/// replacement in one atomic action. Returns the **new** link.
///
/// The replacement inherits the retired link's cap and expiry with its count
/// reset to zero — a refresh yields "this link, but new". Note the consequence
/// recorded in ADR-050: because the count resets, a DM can rotate a 1-use link
/// indefinitely. That is accepted (a DM can already create unlimited links),
/// which is why the cap is a convenience control and must never be described
/// to GMs as a security boundary.
///
/// Rotation is allowed on an expired or exhausted link — a GM can always
/// revive a dead link. It is refused on an already-revoked one, which would
/// otherwise produce two replacements for a single original.
pub async fn rotate_invite_code_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    invite_id: Uuid,
) -> GraphQLResult<WorldInvitePayload> {
    let world_id = world_id_of_invite(state, invite_id).await?;
    require_dm_of_world(state, user_id, is_admin, world_id).await?;

    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let new_code = generate_link_code();

    let replacement: Result<WorldInvite, sqlx::Error> = async {
        let mut tx = conn.begin().await?;
        let now = Utc::now().naive_utc();

        // Retire the source, guarded on it not already being retired. Zero
        // rows means it was — abort rather than mint a second replacement.
        let retired = sqlx::query_as!(
            WorldInvite,
            "UPDATE world_invites SET revoked = true, updated_at = $2
             WHERE id = $1 AND revoked = false
             RETURNING id, world_id, invite_code, max_uses, used_count, expires_at, created_by,
                       created_at, updated_at, revoked, rotated_from",
            invite_id,
            now,
        )
        .fetch_optional(&mut *tx)
        .await?;

        let retired = retired.ok_or(sqlx::Error::RowNotFound)?;

        // Issue the replacement in the same transaction. FR-004: a failure
        // here rolls the retirement back, leaving exactly one usable link.
        let replacement = NewWorldInvite {
            id: Uuid::now_v7(),
            world_id: retired.world_id,
            invite_code: new_code,
            max_uses: retired.max_uses,
            used_count: 0,
            expires_at: rotated_expiry(&retired, now),
            // The rotating GM, who need not be the original creator.
            created_by: user_id,
            created_at: now,
            updated_at: now,
            revoked: false,
            rotated_from: Some(retired.id),
        };

        let inserted = sqlx::query_as!(
            WorldInvite,
            "INSERT INTO world_invites (id, world_id, invite_code, max_uses, used_count,
                 expires_at, created_by, created_at, updated_at, revoked, rotated_from)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             RETURNING id, world_id, invite_code, max_uses, used_count, expires_at, created_by,
                       created_at, updated_at, revoked, rotated_from",
            replacement.id,
            replacement.world_id,
            replacement.invite_code,
            replacement.max_uses,
            replacement.used_count,
            replacement.expires_at,
            replacement.created_by,
            replacement.created_at,
            replacement.updated_at,
            replacement.revoked,
            replacement.rotated_from,
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(inserted)
    }
    .await;
    let replacement = replacement.map_err(|e| match db::Failure::of(&e) {
        db::Failure::NotFound => {
            Error::new("This link has already been revoked and cannot be rotated.")
        }
        _ => Error::new(format!("Failed to rotate invite: {}", e)),
    })?;

    Ok(WorldInvitePayload::from_row(&replacement))
}

/// Spec 027: the expiry a rotation's replacement should carry.
///
/// # Why this is not a plain copy
///
/// FR-014 says the replacement inherits the retired link's expiry, and US1
/// scenario 4 says rotating an **expired** link yields a **usable** one.
/// Copying the expiry verbatim satisfies the first and breaks the second: the
/// replacement is born already dead. Implementation surfaced the conflict;
/// this resolves it.
///
/// The resolution follows the same principle already settled for the use cap.
/// Rotation resets `used_count` because uses-spent is *consumed state*, while
/// the cap is the GM's *setting*. Elapsed time is consumed state by exactly the
/// same logic, and the chosen lifetime is the setting. So a rotated link keeps
/// the lifetime the GM picked — "this link lasts a week" — measured again from
/// now. Cap resets, clock resets, and both settings survive.
///
/// A link with no expiry still has none. A degenerate row whose expiry does not
/// follow its creation keeps its original absolute expiry rather than having a
/// nonsensical duration projected forward.
fn rotated_expiry(
    retired: &WorldInvite,
    now: chrono::NaiveDateTime,
) -> Option<chrono::NaiveDateTime> {
    let expires_at = retired.expires_at?;
    let lifetime = expires_at - retired.created_at;
    if lifetime > chrono::Duration::zero() {
        Some(now + lifetime)
    } else {
        Some(expires_at)
    }
}

/// Resolves the world a link belongs to, so authorization can be checked
/// against it. A missing link is reported as unavailable rather than "not
/// found", keeping this consistent with FR-011.
async fn world_id_of_invite(state: &AppState, invite_id: Uuid) -> GraphQLResult<Uuid> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    sqlx::query_scalar!(
        "SELECT world_id FROM world_invites WHERE id = $1 LIMIT 1",
        invite_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Database error: {}", e)))?
    .ok_or_else(|| Error::new(LINK_UNKNOWN_MESSAGE))
}

/// Spec 027 (FR-008): only a world's DM may create, revoke, or rotate its
/// links.
async fn require_dm_of_world(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<()> {
    if crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        Ok(())
    } else {
        Err(
            Error::new("Only Owners and GMs can manage this world's invite links")
                .extend_with(|_, ext| ext.set("code", "FORBIDDEN")),
        )
    }
}

#[path = "mutations_invites_membership.rs"]
pub mod membership;
pub use membership::*;

// ========== Mutations ==========

#[derive(Default)]
pub struct InviteMutation;

#[async_graphql::Object]
impl InviteMutation {
    /// Generate a new invite code for a world (Owner/GM only)
    pub async fn generate_invite_code(
        &self,
        ctx: &Context<'_>,
        input: GenerateInviteCodeInput,
    ) -> GraphQLResult<WorldInvitePayload> {
        let state = get_app_state(ctx)?;
        let auth_user = get_authenticated_user(ctx)?;
        generate_invite_code_impl(&state, auth_user.user_id, input).await
    }

    /// Spec 027 (FR-002): permanently retire an invite link, with no
    /// replacement. Owner/GM only. Idempotent.
    pub async fn revoke_invite_code(
        &self,
        ctx: &Context<'_>,
        invite_id: Uuid,
    ) -> GraphQLResult<WorldInvitePayload> {
        let state = get_app_state(ctx)?;
        let auth_user = get_authenticated_user(ctx)?;
        revoke_invite_code_impl(&state, auth_user.user_id, auth_user.is_admin, invite_id).await
    }

    /// Spec 027 (FR-003): retire an invite link and issue its replacement in
    /// one atomic action — the old code stops working immediately. Owner/GM
    /// only. Returns the **new** link.
    pub async fn rotate_invite_code(
        &self,
        ctx: &Context<'_>,
        invite_id: Uuid,
    ) -> GraphQLResult<WorldInvitePayload> {
        let state = get_app_state(ctx)?;
        let auth_user = get_authenticated_user(ctx)?;
        rotate_invite_code_impl(&state, auth_user.user_id, auth_user.is_admin, invite_id).await
    }

    /// Join a world using an invite code
    pub async fn join_world(
        &self,
        ctx: &Context<'_>,
        input: JoinWorldInput,
    ) -> GraphQLResult<WorldMembershipPayload> {
        let state = get_app_state(ctx)?;
        let auth_user = get_authenticated_user(ctx)?;
        let joined = join_world_impl(&state, auth_user.user_id, input).await;
        crate::telemetry::first_session::record_join(&joined);
        joined
    }

    /// Update a member's role in a world (Owner/GM only, with permission checks)
    pub async fn update_member_role(
        &self,
        ctx: &Context<'_>,
        input: UpdateMemberRoleInput,
    ) -> GraphQLResult<WorldMembershipPayload> {
        let state = get_app_state(ctx)?;
        let auth_user = get_authenticated_user(ctx)?;
        update_member_role_impl(&state, auth_user.user_id, input).await
    }

    /// Remove a member from a world (Owner/GM only)
    async fn remove_member(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        user_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = get_app_state(ctx)?;
        let auth_user = get_authenticated_user(ctx)?;
        remove_member_impl(&state, auth_user.user_id, world_id, user_id).await
    }
}

#[cfg(test)]
#[path = "mutations_invites_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mutations_invites_use_tests.rs"]
mod use_tests;

#[cfg(test)]
#[path = "mutations_invites_link_tests.rs"]
mod link_tests;
