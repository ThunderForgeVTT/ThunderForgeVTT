//! What the companion's own state row says (spec 123 US1, FR-004).
//!
//! The companion writes `discord_companion_state` every 15 seconds: when it
//! was last seen, its Discord application's name, the servers it is in (with
//! their channels and their linked members, research D2) and its last error
//! per server by fixed reason. The server only reads it: the admin card, a
//! world's Connections page and app-side registration all go by it.

use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use sqlx::PgConnection;
use thunderforge_discord_protocol::state::{CompanionGuild, guilds_from_json};

/// Seen within this long: connected (three missed heartbeats otherwise).
pub const CONNECTED_WITHIN_SECONDS: i64 = 45;

/// The state row, read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CompanionState {
    pub last_seen_at: Option<DateTime<Utc>>,
    pub application_name: Option<String>,
    pub guilds: Vec<CompanionGuild>,
    /// Last error per scope (`companion` or a server's id), fixed reasons.
    pub errors: Vec<(String, String)>,
}

impl CompanionState {
    pub fn from_parts(
        last_seen_at: Option<DateTime<Utc>>,
        application_name: Option<String>,
        guilds: &Value,
        errors: &Value,
    ) -> Self {
        let mut errors: Vec<(String, String)> = errors
            .as_object()
            .map(|map| {
                map.iter()
                    .filter_map(|(scope, reason)| {
                        Some((scope.clone(), reason.as_str()?.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        errors.sort();
        Self {
            last_seen_at,
            application_name: application_name.filter(|n| !n.trim().is_empty()),
            guilds: guilds_from_json(guilds),
            errors,
        }
    }

    /// Whether the companion is connected at `now`: seen within 45 seconds.
    pub fn connected_at(&self, now: DateTime<Utc>) -> bool {
        self.last_seen_at
            .is_some_and(|seen| now - seen <= Duration::seconds(CONNECTED_WITHIN_SECONDS))
    }

    /// Since when it has been offline: its last heartbeat, when it is not
    /// connected; `None` when connected or never seen.
    pub fn offline_since(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if self.connected_at(now) {
            None
        } else {
            self.last_seen_at
        }
    }

    pub fn guild(&self, guild_id: &str) -> Option<&CompanionGuild> {
        self.guilds.iter().find(|g| g.id == guild_id)
    }
}

/// The state row; the empty state when the companion never ran.
pub async fn read(conn: &mut PgConnection) -> Result<CompanionState, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT last_seen_at, application_name, guilds, errors
         FROM discord_companion_state WHERE id = 1"
    )
    .fetch_optional(conn)
    .await?;
    Ok(row
        .map(|r| {
            CompanionState::from_parts(r.last_seen_at, r.application_name, &r.guilds, &r.errors)
        })
        .unwrap_or_default())
}
