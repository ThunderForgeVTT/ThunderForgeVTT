//! What a world's Discord channel should hear (spec 123 T010, FR-060,
//! FR-061).
//!
//! The server renders each happening as a player of the world sees it and
//! queues it here; the companion reads `discord_posts` by its cursor and
//! posts it. The companion never reads world tables (FR-013), so what is
//! queued is all it can know: a hidden roll is queued masked, or not at all.

use sqlx::PgConnection;
use thunderforge_discord_protocol::{PostChoices, PostKind, PostText, channels};
use uuid::Uuid;

/// Queue `text` for `world_id`'s channel, once per `happening_key` (for
/// example `roll:<id>`, `session:<event id>`).
///
/// Queued only while the world is registered (not broken) and its post
/// choices include `kind`; notices always are. Returns the post's id when
/// one was queued, and wakes the companion with it. Runs on the caller's
/// connection, so a caller inside a transaction queues with it.
pub async fn queue_post(
    conn: &mut PgConnection,
    world_id: Uuid,
    happening_key: &str,
    kind: PostKind,
    text: &PostText,
) -> Result<Option<i64>, sqlx::Error> {
    let registration = sqlx::query!(
        "SELECT state, post_choices FROM discord_registrations WHERE world_id = $1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(registration) = registration else {
        return Ok(None);
    };
    if registration.state != "registered" {
        return Ok(None);
    }
    if !PostChoices::from_json(&registration.post_choices).allows(kind) {
        super::telemetry::post(kind, "not_chosen");
        return Ok(None);
    }

    let id = sqlx::query_scalar!(
        "INSERT INTO discord_posts (world_id, happening_key, kind, text)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (happening_key) DO NOTHING
         RETURNING id",
        world_id,
        happening_key,
        kind.as_str(),
        text.to_json(),
    )
    .fetch_optional(&mut *conn)
    .await?;

    if let Some(id) = id {
        sqlx::query!("SELECT pg_notify($1, $2)", channels::POSTS, id.to_string())
            .execute(&mut *conn)
            .await?;
        super::telemetry::post(kind, "queued");
    }
    Ok(id)
}

/// Queue a notice for `channel_id` itself, whatever the world's registration
/// says: the channel told that its world was unregistered, once the
/// registration is gone. Once per `happening_key`; wakes the companion.
pub async fn queue_notice_to_channel(
    conn: &mut PgConnection,
    world_id: Uuid,
    happening_key: &str,
    channel_id: &str,
    text: &PostText,
) -> Result<Option<i64>, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "INSERT INTO discord_posts (world_id, happening_key, kind, text, channel_id)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (happening_key) DO NOTHING
         RETURNING id",
        world_id,
        happening_key,
        PostKind::Notice.as_str(),
        text.to_json(),
        channel_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = id {
        sqlx::query!("SELECT pg_notify($1, $2)", channels::POSTS, id.to_string())
            .execute(&mut *conn)
            .await?;
    }
    Ok(id)
}
