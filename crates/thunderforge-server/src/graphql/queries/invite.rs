//! Invite and world membership queries (Phase 4.10)

use async_graphql::Context;
use uuid::Uuid;

use crate::auth::world_membership::{WorldMembershipError, require_world_member_pg};
use crate::db;
use crate::graphql::*;
use crate::models::{WorldInvite, WorldMember};
use crate::state::AppState;

/// The link behind `code`, whatever its state.
async fn invite_by_code(
    conn: &mut sqlx::PgConnection,
    code: &str,
) -> Result<Option<WorldInvite>, sqlx::Error> {
    sqlx::query_as!(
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
}

/// A world's id, name and description, for a link's preview.
async fn world_preview(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Option<(Uuid, String, Option<String>)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT id, name, description FROM worlds WHERE id = $1 LIMIT 1",
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .map(|w| (w.id, w.name, w.description)))
}

/// Testable core of `InviteQuery::world_invites` (see `actor.rs`'s
/// `_impl` convention).
pub async fn world_invites_impl(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
) -> GraphQLResult<Vec<crate::graphql::mutations_invites::WorldInvitePayload>> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Verify user is Owner/GM of the world. Uses `require_world_member`
    // (falls back to `worlds.created_by` when no `world_members` row
    // exists) rather than a raw lookup, matching the fix applied to
    // `generate_invite_code` (spec 005 US4) — otherwise a world's own
    // owner could not even list their own world's invites, which broke
    // `CampaignSettingsPanel.tsx`'s invite list on mount.
    let role = require_world_member_pg(&mut conn, user_id, world_id)
        .await
        .map_err(|e| match e {
            WorldMembershipError::NotAMember => Error::new("User is not a member of this world"),
            WorldMembershipError::Database(msg) => Error::new(format!("Database error: {}", msg)),
        })?;

    // A Trusted Player is refused with a Player: invites are running the
    // table, not managing its content (ADR-099).
    if !thunderforge_authz::Role::from_stored(&role)
        .is_some_and(thunderforge_authz::Role::runs_the_world)
    {
        return Err(Error::new("Only Owners and GMs can view invite codes"));
    }

    // Load all invites for the world
    let invites: Vec<WorldInvite> = sqlx::query_as!(
        WorldInvite,
        "SELECT id, world_id, invite_code, max_uses, used_count, expires_at, created_by,
                created_at, updated_at, revoked, rotated_from
         FROM world_invites
         WHERE world_id = $1",
        world_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load invites: {}", e)))?;

    // Spec 027 (T035, FR-010): payloads are built by `from_row`, which derives
    // `state` and `remainingUses` rather than leaving each call site to
    // recompute them — the panel previously got only a `"3/10 uses"` string,
    // which cannot express revocation, so a revoked link rendered identically
    // to a working one.
    //
    // Revoked links are deliberately **included**: a GM should be able to see
    // what they retired. This listing stays world-scoped and DM-gated, so it
    // is not the cross-world enumeration FR-009 forbids.
    Ok(invites
        .iter()
        .map(crate::graphql::mutations_invites::WorldInvitePayload::from_row)
        .collect())
}

/// Testable core of `InviteQuery::world_members`.
pub async fn world_members_impl(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
) -> GraphQLResult<Vec<crate::graphql::mutations_invites::WorldMembershipPayload>> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Verify user is a member of the world (any role can view members).
    // Spec 010 fix: this used to be an inline `world_members` lookup
    // with no fallback for a world's own owner — who has no
    // `world_members` row (`create_world` doesn't insert one; see
    // `require_world_member`'s doc comment) — so a world's own DM
    // could never list their own world's membership (discovered while
    // building the actor ownership block, which depends on this query
    // via `useWorldMembers`'s RxDB replication). Routing through
    // `require_world_member` applies the same owner fallback every
    // other world-scoped query/mutation already uses (e.g.
    // `generate_invite_code`).
    require_world_member_pg(&mut conn, user_id, world_id)
        .await
        .map_err(|e| match e {
            WorldMembershipError::NotAMember => Error::new("User is not a member of this world"),
            WorldMembershipError::Database(msg) => Error::new(format!("Database error: {}", msg)),
        })?;

    // Load all members for the world
    let members: Vec<WorldMember> = sqlx::query_as!(
        WorldMember,
        "SELECT id, world_id, user_id, role, joined_at, created_at, updated_at
         FROM world_members
         WHERE world_id = $1",
        world_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load members: {}", e)))?;

    let mut payloads: Vec<crate::graphql::mutations_invites::WorldMembershipPayload> = members
        .into_iter()
        .map(
            |member| crate::graphql::mutations_invites::WorldMembershipPayload {
                id: member.id,
                world_id: member.world_id,
                user_id: member.user_id,
                role: member.role,
                joined_at: member.joined_at.to_string(),
                created_at: member.created_at.to_string(),
                updated_at: member.updated_at.to_string(),
            },
        )
        .collect();

    // Spec 023 (quickstart.md §1: "Confirm the world's GM/Owner appears
    // in the list"): the same missing-row gap `require_world_member`
    // works around above also means the raw `world_members` load just
    // above can omit the world's own creator entirely, since
    // `create_world` never backfills a row for them. Synthesize an
    // Owner entry from `worlds.created_by`/`created_at` when no real row
    // for them exists, so the roster this feature's Players section
    // relies on actually includes the GM/Owner rather than silently
    // dropping them.
    let owner_already_listed = payloads.iter().any(|p| p.role == "Owner");
    if !owner_already_listed {
        let world = sqlx::query!(
            "SELECT created_by, created_at FROM worlds WHERE id = $1 LIMIT 1",
            world_id,
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| Error::new(format!("Failed to load world: {}", e)))?;
        let (created_by, created_at): (Uuid, chrono::NaiveDateTime) =
            (world.created_by, world.created_at);
        if !payloads.iter().any(|p| p.user_id == created_by) {
            payloads.insert(
                0,
                crate::graphql::mutations_invites::WorldMembershipPayload {
                    id: world_id,
                    world_id,
                    user_id: created_by,
                    role: "Owner".to_string(),
                    joined_at: created_at.to_string(),
                    created_at: created_at.to_string(),
                    updated_at: created_at.to_string(),
                },
            );
        }
    }

    Ok(payloads)
}

/// Testable core of `InviteQuery::world_member`.
pub async fn world_member_impl(
    state: &AppState,
    caller_id: Uuid,
    world_id: Uuid,
    user_id: Uuid,
) -> GraphQLResult<Option<crate::graphql::mutations_invites::WorldMembershipPayload>> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Verify caller is a member of the world (spec 010 fix — see
    // `world_members_impl`'s own comment above on the missing owner
    // fallback this inline check used to have).
    require_world_member_pg(&mut conn, caller_id, world_id)
        .await
        .map_err(|e| match e {
            WorldMembershipError::NotAMember => Error::new("User is not a member of this world"),
            WorldMembershipError::Database(msg) => Error::new(format!("Database error: {}", msg)),
        })?;

    // Load the specific member
    let member: Option<WorldMember> = sqlx::query_as!(
        WorldMember,
        "SELECT id, world_id, user_id, role, joined_at, created_at, updated_at
         FROM world_members
         WHERE world_id = $1 AND user_id = $2
         LIMIT 1",
        world_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Database error: {}", e)))?;

    Ok(member.map(
        |member| crate::graphql::mutations_invites::WorldMembershipPayload {
            id: member.id,
            world_id: member.world_id,
            user_id: member.user_id,
            role: member.role,
            joined_at: member.joined_at.to_string(),
            created_at: member.created_at.to_string(),
            updated_at: member.updated_at.to_string(),
        },
    ))
}

/// Testable core of `InviteQuery::world_by_invite_code`.
pub async fn world_by_invite_code_impl(
    state: &AppState,
    code: &str,
) -> GraphQLResult<Option<WorldPreviewPayload>> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Find the invite by code, read the way it was meant (spec 088, FR-006).
    let code = crate::graphql::share_codes::normalize_link_code(code);
    let invite: Option<WorldInvite> = invite_by_code(&mut conn, &code)
        .await
        .map_err(|e| Error::new(format!("Database error: {}", e)))?;

    let invite = match invite {
        Some(inv) => inv,
        None => return Ok(None), // Code not found
    };

    // Spec 027 (FR-011 / SC-005): this preview resolves a code **without**
    // joining, so its validity check has to be exactly as strict as the join
    // path's. Anything it lets through it discloses — the world's name and
    // description — to whoever holds the code.
    //
    // Revocation was missing here entirely: a revoked code still returned the
    // world, which would have made `joinWorld`'s uniform failure pointless.
    // Someone holding a killed link could still confirm it was real and see
    // what it pointed at.
    if invite.revoked {
        return Ok(None);
    }

    if let Some(expires_at) = invite.expires_at {
        use chrono::Utc;
        if expires_at < Utc::now().naive_utc() {
            return Ok(None); // Invite expired
        }
    }

    // Spec 088 (FR-012): `None` is no limit, matching the join predicate.
    if invite
        .max_uses
        .is_some_and(|max_uses| invite.used_count >= max_uses)
    {
        return Ok(None); // Invite exhausted
    }

    // Load the world info
    let world = world_preview(&mut conn, invite.world_id)
        .await
        .map_err(|e| Error::new(format!("Failed to load world: {}", e)))?;

    Ok(world.map(|(id, name, description)| WorldPreviewPayload {
        id: id.to_string(),
        name,
        description,
    }))
}

/// Spec 088 (FR-007): a link's world is shown only to a signed-in caller, so
/// a link pasted somewhere public names no world to a passer-by.
pub async fn world_by_invite_code_for(
    state: &AppState,
    caller: Option<Uuid>,
    code: &str,
) -> GraphQLResult<Option<WorldPreviewPayload>> {
    let Some(caller) = caller else {
        return Ok(None);
    };
    if let Some(preview) = world_by_invite_code_impl(state, code).await? {
        return Ok(Some(preview));
    }
    // Spec 088 (FR-008): a signed-in caller is told why the link admits no
    // one, before they press Join, with `joinWorld`'s own code and message.
    // A member of the link's world is not refused: their world is shown and
    // the page says they are already in it.
    let code = crate::graphql::share_codes::normalize_link_code(code);
    if let Some(preview) = member_preview(state, caller, code.clone()).await? {
        return Ok(Some(preview));
    }
    let link = crate::graphql::mutations_invites::link_state_of(state, code).await?;
    Err(crate::graphql::mutations_invites::link_refusal(link))
}

/// The world behind `code` when `caller` already belongs to it, whatever
/// the link's state.
async fn member_preview(
    state: &AppState,
    caller: Uuid,
    code: String,
) -> GraphQLResult<Option<WorldPreviewPayload>> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let world_id: Option<Uuid> = sqlx::query_scalar!(
        "SELECT world_id FROM world_invites WHERE invite_code = $1 LIMIT 1",
        code,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Database error: {}", e)))?;
    let Some(world_id) = world_id else {
        return Ok(None);
    };
    let is_member =
        crate::graphql::mutations_invites::is_member_or_owner(&mut conn, caller, world_id)
            .await
            .map_err(|e| Error::new(format!("Database error: {}", e)))?;
    if !is_member {
        return Ok(None);
    }
    let world = world_preview(&mut conn, world_id)
        .await
        .map_err(|e| Error::new(format!("Failed to load world: {}", e)))?;
    Ok(world.map(|(id, name, description)| WorldPreviewPayload {
        id: id.to_string(),
        name,
        description,
    }))
}

/// Testable core of `InviteQuery::already_member`.
pub async fn already_member_impl(
    state: &AppState,
    user_id: Uuid,
    code: &str,
) -> GraphQLResult<bool> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Find the invite by code, read the way it was meant (spec 088, FR-006).
    let code = crate::graphql::share_codes::normalize_link_code(code);
    let invite: Option<WorldInvite> = invite_by_code(&mut conn, &code)
        .await
        .map_err(|e| Error::new(format!("Database error: {}", e)))?;

    // Spec 027 (FR-011 / SC-005): an unknown code answers `false`, not an
    // error. You cannot be a member via a code that does not exist, so `false`
    // is both correct and non-disclosing.
    //
    // This previously returned `Error::new("Invalid invite code")`. The join
    // page requests `worldByInviteCode` and `alreadyMember` in one operation,
    // so an unknown code produced a GraphQL error while a revoked one — whose
    // row exists — returned cleanly. The two rendered differently, which made
    // the whole uniform-failure design pointless: a visitor could tell a code
    // that was never real from one that had been killed. Caught by
    // `access-links.spec.ts` comparing the two rendered pages rather than
    // checking each in isolation.
    let Some(invite) = invite else {
        return Ok(false);
    };

    // The owner counts as a member though they have no `world_members` row,
    // so their own link shows "already a member" rather than a Join button
    // that would burn a use (owner's rule, 2026-10-09).
    let is_member =
        crate::graphql::mutations_invites::is_member_or_owner(&mut conn, user_id, invite.world_id)
            .await
            .map_err(|e| Error::new(format!("Database error: {}", e)))?;

    Ok(is_member)
}

#[derive(Default)]
pub struct InviteQuery;

#[async_graphql::Object]
impl InviteQuery {
    /// Get all invites for a world (Owner/GM only)
    async fn world_invites(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<crate::graphql::mutations_invites::WorldInvitePayload>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        world_invites_impl(state, auth_user.user_id, world_id).await
    }

    /// Get all members of a world
    async fn world_members(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<crate::graphql::mutations_invites::WorldMembershipPayload>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        world_members_impl(state, auth_user.user_id, world_id).await
    }

    /// Get a specific member's info
    async fn world_member(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        user_id: Uuid,
    ) -> GraphQLResult<Option<crate::graphql::mutations_invites::WorldMembershipPayload>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        world_member_impl(state, auth_user.user_id, world_id, user_id).await
    }

    /// Get world info by invite code (for /join/:code landing page).
    /// Spec 088 (FR-007): nothing for a signed-out caller.
    async fn world_by_invite_code(
        &self,
        ctx: &Context<'_>,
        code: String,
    ) -> GraphQLResult<Option<WorldPreviewPayload>> {
        let state = app_state(ctx)?;
        let caller = ctx
            .data_opt::<crate::auth_middleware::AuthenticatedUser>()
            .map(|user| user.user_id);
        world_by_invite_code_for(state, caller, &code).await
    }

    /// Check if current user is already a member of world via invite code
    async fn already_member(&self, ctx: &Context<'_>, code: String) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        already_member_impl(state, auth_user.user_id, &code).await
    }
}

#[derive(async_graphql::SimpleObject)]
pub struct WorldPreviewPayload {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{
        already_member_impl, world_by_invite_code_impl, world_invites_impl, world_member_impl,
        world_members_impl,
    };
    use crate::test_support::pg::{
        TestDb, insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    fn insert_test_invite(
        conn: &mut TestDb,
        world_id: uuid::Uuid,
        created_by: uuid::Uuid,
        max_uses: i32,
        used_count: i32,
        expires_at: Option<chrono::NaiveDateTime>,
    ) -> String {
        insert_test_invite_with_revocation(
            conn, world_id, created_by, max_uses, used_count, expires_at, false,
        )
    }

    fn insert_test_invite_with_revocation(
        conn: &mut TestDb,
        world_id: uuid::Uuid,
        created_by: uuid::Uuid,
        max_uses: i32,
        used_count: i32,
        expires_at: Option<chrono::NaiveDateTime>,
        revoked: bool,
    ) -> String {
        let now = chrono::Utc::now().naive_utc();
        // Spec 027: was `format!("T{}", now_v7()...)`. A v7 UUID front-loads a
        // millisecond timestamp, so invites created back-to-back shared a
        // prefix and collided on `world_invites_invite_code_key` — the exact
        // defect spec 005 fixed in production code, still living here. Uses
        // the shared v4-based generator now.
        let code = crate::graphql::share_codes::generate_link_code();
        let invite_code = code.clone();
        // Test callers pass `0` for no limit.
        let max_uses = (max_uses > 0).then_some(max_uses);
        conn.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_invites (id, world_id, invite_code, max_uses, used_count,
                         expires_at, created_by, created_at, updated_at, revoked, rotated_from)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9, NULL)",
                    uuid::Uuid::now_v7(),
                    world_id,
                    invite_code,
                    max_uses,
                    used_count,
                    expires_at,
                    created_by,
                    now,
                    revoked,
                )
                .execute(c)
                .await
                .expect("failed to insert test invite");
            })
        });
        code
    }

    #[tokio::test]
    async fn world_invites_rejects_a_plain_player() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let player_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        drop(conn);

        let result = world_invites_impl(&state, player_id, world_id).await;

        assert!(
            result.is_err(),
            "a plain Player must not be able to view invite codes"
        );
    }

    #[tokio::test]
    async fn world_invites_allows_the_owner_via_created_by_fallback() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_invite(&mut conn, world_id, owner_id, 5, 0, None);
        drop(conn);

        let invites = world_invites_impl(&state, owner_id, world_id)
            .await
            .expect("the world's own owner must be able to list its invites, even with no world_members row");

        assert_eq!(invites.len(), 1);
    }

    #[tokio::test]
    async fn world_members_allows_the_owner_via_created_by_fallback() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        drop(conn);

        let members = world_members_impl(&state, owner_id, world_id)
            .await
            .expect("the world's own owner must be able to list its members, even with no world_members row");

        // Spec 023 (quickstart.md §1): with no explicit world_members row
        // of their own, the owner must still be synthesized into the
        // returned list rather than silently omitted.
        assert_eq!(
            members.len(),
            1,
            "the synthesized owner entry must be present"
        );
        assert_eq!(members[0].user_id, owner_id);
        assert_eq!(members[0].role, "Owner");
    }

    #[tokio::test]
    async fn world_members_does_not_duplicate_an_owner_with_a_real_row() {
        // Spec 023: if the owner *does* have a real `world_members` row
        // (e.g. backfilled some other way), the synthesized fallback
        // entry must not also be added alongside it.
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, owner_id, "Owner");
        drop(conn);

        let members = world_members_impl(&state, owner_id, world_id)
            .await
            .expect("the world's own owner must be able to list its members");

        assert_eq!(members.len(), 1, "no duplicate synthesized owner entry");
        assert_eq!(members[0].user_id, owner_id);
    }

    #[tokio::test]
    async fn world_members_rejects_non_member() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let outsider_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        drop(conn);

        let result = world_members_impl(&state, outsider_id, world_id).await;

        assert!(
            result.is_err(),
            "a non-member must not be able to list a world's members"
        );
    }

    #[tokio::test]
    async fn world_member_returns_the_specific_row() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let player_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        drop(conn);

        let member = world_member_impl(&state, owner_id, world_id, player_id)
            .await
            .expect("owner should be able to look up a member")
            .expect("the player's row should exist");

        assert_eq!(member.role, "Player");
    }

    #[tokio::test]
    async fn world_by_invite_code_returns_none_for_an_expired_invite() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let past = chrono::Utc::now().naive_utc() - chrono::Duration::hours(1);
        let code = insert_test_invite(&mut conn, world_id, owner_id, 5, 0, Some(past));
        drop(conn);

        let result = world_by_invite_code_impl(&state, &code)
            .await
            .expect("query itself should not error");

        assert!(
            result.is_none(),
            "an expired invite must not resolve a world"
        );
    }

    #[tokio::test]
    async fn world_by_invite_code_returns_none_for_an_exhausted_invite() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let code = insert_test_invite(&mut conn, world_id, owner_id, 3, 3, None);
        drop(conn);

        let result = world_by_invite_code_impl(&state, &code)
            .await
            .expect("query itself should not error");

        assert!(
            result.is_none(),
            "an exhausted invite (used_count >= max_uses) must not resolve a world"
        );
    }

    #[tokio::test]
    async fn world_by_invite_code_returns_world_for_a_valid_invite() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let code = insert_test_invite(&mut conn, world_id, owner_id, 5, 1, None);
        drop(conn);

        let result = world_by_invite_code_impl(&state, &code)
            .await
            .expect("query itself should not error")
            .expect("a valid, non-exhausted invite must resolve its world");

        assert_eq!(result.id, world_id.to_string());
    }

    /// Spec 088 (T016, FR-007): a signed-out caller learns nothing from a
    /// live link, while a signed-in one sees its world.
    #[tokio::test]
    async fn world_by_invite_code_names_no_world_to_a_signed_out_caller() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let visitor = insert_test_user(&mut conn);
        let code = insert_test_invite(&mut conn, world_id, owner_id, 5, 0, None);
        drop(conn);

        let signed_out = super::world_by_invite_code_for(&state, None, &code)
            .await
            .expect("the query itself does not error");
        assert!(signed_out.is_none(), "no world for a signed-out caller");

        let signed_in = super::world_by_invite_code_for(&state, Some(visitor), &code)
            .await
            .expect("the query itself does not error")
            .expect("a signed-in caller sees the link's world");
        assert_eq!(signed_in.id, world_id.to_string());
    }

    /// Spec 088 (FR-008): before Join, a signed-in visitor reads why a dead
    /// link admits no one; a member of its world is shown the world instead.
    #[tokio::test]
    async fn a_signed_in_visitor_reads_why_a_dead_link_admits_no_one() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let visitor = insert_test_user(&mut conn);
        let revoked =
            insert_test_invite_with_revocation(&mut conn, world_id, owner_id, 5, 0, None, true);
        drop(conn);

        let err = super::world_by_invite_code_for(&state, Some(visitor), &revoked)
            .await
            .err()
            .expect("a revoked link is refused with its reason");
        let code = err
            .extensions
            .as_ref()
            .and_then(|ext| ext.get("code"))
            .map(|value| value.to_string());
        assert_eq!(code.as_deref(), Some("\"LINK_REVOKED\""));

        let unknown = super::world_by_invite_code_for(&state, Some(visitor), "NOSUCHCODE")
            .await
            .err()
            .expect("an unknown code is refused");
        assert_eq!(
            unknown.message,
            crate::graphql::mutations_invites::LINK_UNKNOWN_MESSAGE
        );

        let owner_view = super::world_by_invite_code_for(&state, Some(owner_id), &revoked)
            .await
            .expect("the owner is not refused")
            .expect("the owner sees their world");
        assert_eq!(owner_view.id, world_id.to_string());

        assert!(
            super::world_by_invite_code_for(&state, None, &revoked)
                .await
                .expect("signed out is never an error")
                .is_none()
        );
    }

    #[tokio::test]
    async fn already_member_reflects_membership_state() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let player_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let code = insert_test_invite(&mut conn, world_id, owner_id, 5, 0, None);
        drop(conn);

        let is_member = already_member_impl(&state, player_id, &code)
            .await
            .expect("query should not error");
        assert!(
            is_member,
            "an already-accepted member must be reported as already a member"
        );

        // The owner has no world_members row but is a member all the same:
        // their own link must not offer a Join that would burn a use.
        let owner = already_member_impl(&state, owner_id, &code).await;
        assert!(matches!(owner, Ok(true)));

        let stranger_id = {
            let mut conn = test_db();
            insert_test_user(&mut conn)
        };
        let not_yet = already_member_impl(&state, stranger_id, &code).await;
        assert!(matches!(not_yet, Ok(false)));
    }

    /// Spec 027 (FR-011 / SC-005): the preview must not disclose a world
    /// behind a dead code. Revocation was previously unchecked here, so a
    /// revoked link still returned the world's name — which would have made
    /// `joinWorld`'s uniform failure pointless, since the holder of a killed
    /// link could confirm it was real and see what it pointed at.
    #[tokio::test]
    async fn world_by_invite_code_hides_the_world_behind_every_dead_code() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let past = chrono::Utc::now().naive_utc() - chrono::Duration::days(1);
        let expired = insert_test_invite(&mut conn, world_id, owner_id, 5, 0, Some(past));
        let exhausted = insert_test_invite(&mut conn, world_id, owner_id, 3, 3, None);
        let revoked =
            insert_test_invite_with_revocation(&mut conn, world_id, owner_id, 5, 0, None, true);
        drop(conn);

        for (label, code) in [
            ("expired", expired),
            ("exhausted", exhausted),
            ("revoked", revoked),
        ] {
            let result = world_by_invite_code_impl(&state, &code)
                .await
                .expect("query should not error");
            assert!(
                result.is_none(),
                "a {label} code must not disclose the world it points at"
            );
        }
    }

    /// FR-010: revoked links stay listed for their GM — they need to see what
    /// they retired. This is world-scoped and DM-gated, so it is not the
    /// cross-world enumeration FR-009 forbids.
    #[tokio::test]
    async fn world_invites_lists_revoked_links_with_their_state() {
        use crate::graphql::mutations_invites::WorldAccessLinkState;

        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let active = insert_test_invite(&mut conn, world_id, owner_id, 5, 1, None);
        let revoked =
            insert_test_invite_with_revocation(&mut conn, world_id, owner_id, 5, 0, None, true);
        drop(conn);

        let listed = world_invites_impl(&state, owner_id, world_id)
            .await
            .expect("a DM may list their own world's links");

        let active_row = listed
            .iter()
            .find(|i| i.invite_code == active)
            .expect("the active link must be listed");
        assert_eq!(active_row.state, WorldAccessLinkState::Active);
        assert_eq!(active_row.remaining_uses, Some(4));

        let revoked_row = listed
            .iter()
            .find(|i| i.invite_code == revoked)
            .expect("a revoked link must remain visible to its GM");
        assert_eq!(revoked_row.state, WorldAccessLinkState::Revoked);
    }

    /// FR-011 / SC-005: `alreadyMember` must not become the side channel that
    /// distinguishes a never-issued code from a revoked one. The join page
    /// requests it alongside `worldByInviteCode` in a single operation, so an
    /// error here changes what the visitor sees.
    #[tokio::test]
    async fn already_member_answers_false_for_an_unknown_code_rather_than_erroring() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let revoked =
            insert_test_invite_with_revocation(&mut conn, world_id, owner_id, 5, 0, None, true);
        let visitor = insert_test_user(&mut conn);
        drop(conn);

        let unknown = already_member_impl(&state, visitor, "ZZZZZZZZZZZZZZZZZZZZ")
            .await
            .expect("an unknown code must answer, not error");
        let for_revoked = already_member_impl(&state, visitor, &revoked)
            .await
            .expect("a revoked code must answer, not error");

        assert!(!unknown);
        assert_eq!(
            unknown, for_revoked,
            "an unknown code and a revoked one must be indistinguishable here"
        );
    }
}
