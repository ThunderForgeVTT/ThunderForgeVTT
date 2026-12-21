//! What spec 123's server tests share: Discord ids, links, the companion's
//! report of a server, a world and its Game Master, a request asked in
//! Discord and decided.

use serde_json::{Value, json};
use thunderforge_discord_protocol::Outcome;
use thunderforge_discord_protocol::state::{CompanionChannel, CompanionGuild};
use uuid::Uuid;

use super::requests::decide_one;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::{own_connection, test_app_state};

/// A fresh Discord id (18 digits).
pub fn snowflake() -> String {
    let n = Uuid::new_v4().as_u128() % 900_000_000_000_000_000;
    (100_000_000_000_000_000 + n).to_string()
}

/// A person and the world they created (its Game Master).
pub fn gm_world() -> (Uuid, Uuid) {
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    (gm, world)
}

pub fn user() -> Uuid {
    insert_test_user(&mut test_db())
}

/// Link a fresh Discord account to `user_id`; its id.
pub async fn link(user_id: Uuid) -> String {
    let discord = snowflake();
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "INSERT INTO discord_links (user_id, discord_user_id, display_name) VALUES ($1, $2, 'Mira')",
        user_id,
        discord
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    discord
}

/// A server as the companion reports it: one text channel per name given,
/// and `members` among its linked members.
pub fn guild(channels: &[&str], members: &[&str]) -> CompanionGuild {
    CompanionGuild {
        id: snowflake(),
        name: format!("Guild {}", &Uuid::new_v4().simple().to_string()[..6]),
        channels: channels
            .iter()
            .map(|name| CompanionChannel {
                id: snowflake(),
                name: (*name).to_owned(),
            })
            .collect(),
        linked_members: members.iter().map(|m| (*m).to_owned()).collect(),
        ..CompanionGuild::default()
    }
}

/// The companion reports `guild` now (and is seen now), leaving every other
/// test's servers as they are.
pub async fn report(guild: &CompanionGuild) {
    let mut conn = own_connection().await.unwrap();
    let entry = serde_json::to_value(guild).unwrap();
    sqlx::query!(
        "INSERT INTO discord_companion_state (id, last_seen_at, guilds) VALUES (1, now(), jsonb_build_array($1::jsonb))
         ON CONFLICT (id) DO UPDATE SET last_seen_at = now(),
             guilds = (SELECT coalesce(jsonb_agg(g), '[]'::jsonb)
                       FROM jsonb_array_elements(discord_companion_state.guilds) g
                       WHERE g->>'id' <> $2) || jsonb_build_array($1::jsonb)",
        entry,
        guild.id,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

/// Ask in Discord, as `discord_user_id` in `guild_id`'s `channel_id`, and
/// decide it with the feature on. The outcome.
pub async fn ask_in_discord(
    kind: &str,
    discord_user_id: &str,
    guild_id: &str,
    channel_id: &str,
    body: Value,
) -> Outcome {
    let id = Uuid::now_v7();
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        id,
        format!("test-{}", Uuid::new_v4().simple()),
        kind,
        discord_user_id,
        guild_id,
        channel_id,
        body,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    let state = test_app_state();
    assert_eq!(
        decide_one(&state, Some(true), Some(id)).await.unwrap(),
        Some(id)
    );
    let mut conn = own_connection().await.unwrap();
    let outcome = sqlx::query_scalar!("SELECT outcome FROM discord_requests WHERE id = $1", id)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
        .expect("decided");
    serde_json::from_value(outcome).unwrap()
}

/// The texts queued for `world_id`, oldest first, with the channel each
/// names outright.
pub async fn queued(world_id: Uuid) -> Vec<(String, Option<String>)> {
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "SELECT text, channel_id FROM discord_posts WHERE world_id = $1 ORDER BY id",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| {
        (
            r.text
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            r.channel_id,
        )
    })
    .collect()
}

/// The registration-changed events recorded for `world_id`, oldest first.
pub async fn registration_events(world_id: Uuid) -> Vec<Value> {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!(
        "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = $2 ORDER BY id",
        world_id,
        crate::world_events::EVENT_CODE_DISCORD_REGISTRATION_CHANGED
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|v| v.unwrap_or(json!(null)))
    .collect()
}

/// Run `body` on a current-thread runtime with the feature on (or off) and
/// a Discord application set, seen by this thread only.
pub fn with_feature<F: std::future::Future>(on: bool, body: impl FnOnce() -> F) {
    crate::settings::test_env::thread_env(
        &[
            (
                "THUNDERFORGE_FEATURE_DISCORD_COMPANION",
                Some(if on { "true" } else { "false" }),
            ),
            ("DISCORD_CLIENT_ID", Some("123456789012345678")),
            ("DISCORD_CLIENT_SECRET", Some("not-a-secret")),
        ],
        || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(body());
        },
    );
}
