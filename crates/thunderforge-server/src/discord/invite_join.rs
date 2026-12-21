//! Following a Discord invite's button (spec 123 US4, FR-041 to FR-043):
//! what its holder sees, and joining with it. The invite is used in the
//! joining transaction and only by it (spec 027); looking at it, or being
//! refused, uses nothing.

use async_graphql::{Error, Result as GraphQLResult};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::graphql::require_enabled;
use super::invites::{DiscordInviteJoined, DiscordInvitePreview, db, open_character};
use super::role_limits::Grant;
use crate::graphql::mutations_invites::{is_member_or_owner, refuse_if_paused_pg};
use crate::image_generation::admission::refusal;
use crate::mcp::oauth::tokens::hash_secret;
use crate::state::AppState;

/// The world event of a member joining (as `joinWorld` records it).
const EVENT_CODE_MEMBER_JOINED: i32 = 3;

/// An invite by its token, as stored.
struct Held {
    id: Uuid,
    world_id: Uuid,
    world_name: String,
    invited_by: Option<String>,
    discord_user_id: String,
    offered_actor_id: Option<Uuid>,
    offered_actor_name: Option<String>,
    role: String,
    state: String,
    expires_at: DateTime<Utc>,
}

fn unknown() -> Error {
    refusal(
        "INVITE_UNKNOWN",
        "This invite link is not one ThunderForge knows.",
    )
}

async fn held(conn: &mut PgConnection, token: &str) -> GraphQLResult<Held> {
    sqlx::query_as!(
        Held,
        r#"SELECT i.id, i.world_id, w.name AS world_name, u.username AS "invited_by?",
                  i.discord_user_id, i.offered_actor_id, a.label AS "offered_actor_name?",
                  i.role, i.state, i.expires_at
           FROM discord_invites i
           JOIN worlds w ON w.id = i.world_id
           LEFT JOIN users u ON u.id = i.created_by
           LEFT JOIN world_actors a ON a.id = i.offered_actor_id
           WHERE i.token_hash = $1"#,
        hash_secret(token)
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?
    .ok_or_else(unknown)
}

/// What a held invite admits: `usable`, `used`, `revoked` or `expired`.
fn usable_state(h: &Held) -> &str {
    match h.state.as_str() {
        "used" => "used",
        "revoked" => "revoked",
        _ if h.expires_at <= Utc::now() => "expired",
        "expired" => "expired",
        _ => "usable",
    }
}

fn unusable(state: &str) -> Error {
    match state {
        "used" => refusal(
            "INVITE_USED",
            "This invite has already been used. Ask your Game Master for a new one.",
        ),
        "revoked" => refusal("INVITE_REVOKED", "Your Game Master withdrew this invite."),
        _ => refusal(
            "INVITE_EXPIRED",
            "This invite has expired. Ask your Game Master for a new one.",
        ),
    }
}

/// `discordInvite(token)`. Looking at an invite uses nothing.
pub async fn preview(
    state: &AppState,
    user_id: Uuid,
    token: &str,
) -> GraphQLResult<DiscordInvitePreview> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let h = held(&mut conn, token).await?;
    let still_open = match h.offered_actor_id {
        Some(actor) => open_character(&mut conn, h.world_id, actor)
            .await
            .map_err(db)?
            .is_some(),
        None => false,
    };
    let already_member = is_member_or_owner(&mut conn, user_id, h.world_id)
        .await
        .map_err(db)?;
    Ok(DiscordInvitePreview {
        state: usable_state(&h).to_owned(),
        world_id: h.world_id,
        world_name: h.world_name,
        invited_by: h.invited_by,
        offered_actor_id: h.offered_actor_id.filter(|_| still_open),
        offered_actor_name: h.offered_actor_name.filter(|_| still_open),
        role: Grant::parse(&h.role).unwrap_or(Grant::Player),
        already_member,
    })
}

/// Why a join's transaction rolled back.
enum JoinRefused {
    Unusable,
    AlreadyMember,
    Refused(Error),
    Database(sqlx::Error),
}

impl From<sqlx::Error> for JoinRefused {
    fn from(e: sqlx::Error) -> Self {
        JoinRefused::Database(e)
    }
}

fn already_member() -> Error {
    refusal(
        "ALREADY_MEMBER",
        crate::graphql::mutations_invites::ALREADY_A_MEMBER_MESSAGE,
    )
}

/// `joinWithDiscordInvite(token)`: join with the invite's role. The invite
/// is used in the joining transaction, and only by it (spec 027): a refusal
/// (already a member, a paused world) uses nothing.
pub async fn join(
    state: &AppState,
    user_id: Uuid,
    token: &str,
) -> GraphQLResult<DiscordInviteJoined> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let h = held(&mut conn, token).await?;
    if is_member_or_owner(&mut conn, user_id, h.world_id)
        .await
        .map_err(db)?
    {
        return Err(already_member());
    }
    let joined: Result<(Grant, bool, bool), JoinRefused> = async {
        let mut tx = conn.begin().await?;
        let used = sqlx::query!(
            "UPDATE discord_invites SET state = 'used', used_by = $2, used_at = now()
             WHERE id = $1 AND state IN ('sent', 'undeliverable') AND expires_at > now()
             RETURNING role",
            h.id,
            user_id
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(used) = used else {
            return Err(JoinRefused::Unusable);
        };
        let role = Grant::parse(&used.role).unwrap_or(Grant::Player);
        // Again under the invite's lock: a join of the same person racing
        // this one has committed by now.
        if is_member_or_owner(&mut tx, user_id, h.world_id)
            .await
            .map_err(|e| JoinRefused::Refused(db(e)))?
        {
            return Err(JoinRefused::AlreadyMember);
        }
        refuse_if_paused_pg(&mut tx, h.world_id)
            .await
            .map_err(|e| JoinRefused::Refused(e.into()))?;
        let now = Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_members (id, world_id, user_id, role, joined_at, created_at,
                 updated_at)
             VALUES ($1, $2, $3, $4, $5, $5, $5)",
            Uuid::now_v7(),
            h.world_id,
            user_id,
            role.as_stored(),
            now,
        )
        .execute(&mut *tx)
        .await?;

        // FR-042: joined with a ThunderForge account that signs in with the
        // Discord account invited: link it, unless either side is linked.
        let signs_in_with_it = sqlx::query_scalar!(
            "SELECT EXISTS (
                 SELECT 1 FROM user_oauth_accounts a
                 JOIN oauth_providers p ON p.id = a.provider_id AND p.provider_key = 'discord'
                 WHERE a.user_id = $1 AND a.provider_user_id = $2)",
            user_id,
            h.discord_user_id
        )
        .fetch_one(&mut *tx)
        .await?
        .unwrap_or(false);
        if signs_in_with_it {
            sqlx::query!(
                "INSERT INTO discord_links (user_id, discord_user_id, display_name, linked_at)
                 VALUES ($1, $2, '', now())
                 ON CONFLICT DO NOTHING",
                user_id,
                h.discord_user_id
            )
            .execute(&mut *tx)
            .await?;
        }
        let link = sqlx::query_scalar!(
            "SELECT discord_user_id FROM discord_links WHERE user_id = $1",
            user_id
        )
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let linked = link.as_deref() == Some(h.discord_user_id.as_str());
        Ok((role, linked, link.is_none()))
    }
    .await;
    let (role, discord_linked, link_offered) = match joined {
        Ok(done) => done,
        Err(JoinRefused::Unusable) => {
            let now = held(&mut conn, token).await?;
            return Err(unusable(usable_state(&now)));
        }
        Err(JoinRefused::AlreadyMember) => return Err(already_member()),
        Err(JoinRefused::Refused(e)) => return Err(e),
        Err(JoinRefused::Database(e))
            if matches!(crate::db::Failure::of(&e), crate::db::Failure::Unique(_)) =>
        {
            return Err(already_member());
        }
        Err(JoinRefused::Database(e)) => return Err(db(e)),
    };

    // Announced outside the transaction: a failure to announce the join
    // must not undo it.
    crate::world_events::record_world_event_pg(
        &mut conn,
        h.world_id,
        EVENT_CODE_MEMBER_JOINED,
        Some(json!({ "user_id": user_id, "role": role.as_stored() })),
        user_id,
    )
    .await?;
    let offered = match h.offered_actor_id {
        Some(actor) => open_character(&mut conn, h.world_id, actor)
            .await
            .map_err(db)?
            .map(|_| actor),
        None => None,
    };
    Ok(DiscordInviteJoined {
        world_id: h.world_id,
        role,
        offered_actor_id: offered,
        discord_linked,
        link_offered,
    })
}
