//! Who a Discord account is here (spec 123 T011, FR-021).
//!
//! The companion acts for a Discord member only through the ThunderForge
//! account they linked (`discord_links`), and never with more than that
//! account may do: a request is decided as that person, by the same checks
//! the app makes. An unlinked member is refused with `not_linked`.

use sqlx::PgConnection;
use thunderforge_discord_protocol::RefusalReason;
use uuid::Uuid;

use super::Refusal;

/// The account linked to `discord_user_id`, if any.
pub async fn linked_user(
    conn: &mut PgConnection,
    discord_user_id: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT user_id FROM discord_links WHERE discord_user_id = $1",
        discord_user_id
    )
    .fetch_optional(conn)
    .await
}

/// The account a request acts for; `not_linked` when there is none.
pub async fn resolve(conn: &mut PgConnection, discord_user_id: &str) -> Result<Uuid, Refusal> {
    linked_user(conn, discord_user_id)
        .await?
        .ok_or(Refusal::Refused(RefusalReason::NotLinked))
}
