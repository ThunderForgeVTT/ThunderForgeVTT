//! What a live connection may do (spec 107, FR-016–FR-027).
//!
//! A grant is read from the database at each call, behind a five-second
//! cache, so a revocation or a Game Master turning a capability off is
//! honoured within five seconds (SC-006) without a query per tool call.

use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use super::models::{WorldAssistantCapabilitiesRow, strings};
use crate::schema::world_assistant_capabilities;

/// A connection unused this long is ended (FR-024).
pub const IDLE_LIMIT: chrono::Duration = chrono::Duration::days(90);

/// How long a read grant or capability may be trusted (SC-006).
pub const CACHE_FOR: Duration = Duration::from_secs(5);

/// Whose eyes a connection uses in one world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Perspective {
    /// The person runs the world and connected as its Game Master.
    GameMaster,
    /// The person connected as one character: theirs to play.
    Character,
}

impl Perspective {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "game_master" => Some(Self::GameMaster),
            "character" => Some(Self::Character),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::GameMaster => "game_master",
            Self::Character => "character",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldGrant {
    pub world_id: Uuid,
    pub perspective: Perspective,
    /// The character, for [`Perspective::Character`].
    pub actor_id: Option<Uuid>,
}

/// One live connection: who, through which client, may do what, where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpGrant {
    pub connection_id: Uuid,
    pub user_id: Uuid,
    pub client_name: String,
    pub scopes: BTreeSet<String>,
    pub worlds: Vec<WorldGrant>,
}

impl McpGrant {
    pub fn world(&self, world_id: Uuid) -> Option<&WorldGrant> {
        self.worlds.iter().find(|w| w.world_id == world_id)
    }
}

/// What the executor puts in a GraphQL request's data, so resolvers (and the
/// provenance extension) know a call came through an assistant.
#[derive(Debug, Clone)]
pub struct McpCall {
    pub connection_id: Uuid,
    pub user_id: Uuid,
    pub client_name: String,
    pub tool: String,
    pub writes: bool,
}

/// A world's assistant capabilities (FR-027). No row means [`Default`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldCapabilities {
    pub players_connect: bool,
    pub players_write: bool,
    pub game_masters_connect: bool,
    pub gm_character_write: bool,
}

impl Default for WorldCapabilities {
    fn default() -> Self {
        Self {
            players_connect: false,
            players_write: false,
            game_masters_connect: true,
            gm_character_write: false,
        }
    }
}

impl WorldCapabilities {
    /// As stored, except that players cannot write where they cannot connect.
    pub fn from_flags(
        players_connect: bool,
        players_write: bool,
        game_masters_connect: bool,
        gm_character_write: bool,
    ) -> Self {
        Self {
            players_connect,
            players_write: players_write && players_connect,
            game_masters_connect,
            gm_character_write,
        }
    }
}

/// Why a connection is no longer live, if it is not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotLive {
    Revoked,
    /// Unused past [`IDLE_LIMIT`]; the caller records it as revoked.
    Idle,
}

pub fn liveness(
    revoked_at: Option<DateTime<Utc>>,
    last_used_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<(), NotLive> {
    if revoked_at.is_some() {
        return Err(NotLive::Revoked);
    }
    if now - last_used_at > IDLE_LIMIT {
        return Err(NotLive::Idle);
    }
    Ok(())
}

/// The grant behind a connection, or `None` when it is not live. A
/// connection found idle is revoked here, so the list shows why it ended.
pub async fn load_live_grant(
    conn: &mut sqlx::PgConnection,
    connection_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<McpGrant>, sqlx::Error> {
    let Some(row) = sqlx::query!(
        r#"SELECT id, user_id, client_name, scopes AS "scopes: Vec<Option<String>>",
                  last_used_at, revoked_at
           FROM assistant_connections WHERE id = $1"#,
        connection_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    match liveness(row.revoked_at, row.last_used_at, now) {
        Ok(()) => {}
        Err(NotLive::Revoked) => return Ok(None),
        Err(NotLive::Idle) => {
            sqlx::query!(
                "UPDATE assistant_connections SET revoked_at = $1, revoked_reason = 'idle'
                 WHERE id = $2 AND revoked_at IS NULL",
                now,
                connection_id,
            )
            .execute(&mut *conn)
            .await?;
            return Ok(None);
        }
    }
    let worlds = sqlx::query!(
        "SELECT world_id, perspective, actor_id FROM assistant_connection_worlds
         WHERE connection_id = $1",
        connection_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter_map(|w| {
        Some(WorldGrant {
            world_id: w.world_id,
            perspective: Perspective::parse(&w.perspective)?,
            actor_id: w.actor_id,
        })
    })
    .collect();
    Ok(Some(McpGrant {
        connection_id: row.id,
        user_id: row.user_id,
        client_name: row.client_name,
        scopes: strings(row.scopes).into_iter().collect(),
        worlds,
    }))
}

/// A world's capabilities, on a Diesel connection: kept for
/// `graphql::types`'s `assistantCapabilities` until it moves to
/// [`world_capabilities_pg`] (spec 109).
pub fn world_capabilities(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> QueryResult<WorldCapabilities> {
    Ok(world_assistant_capabilities::table
        .find(world_id)
        .select(WorldAssistantCapabilitiesRow::as_select())
        .first(conn)
        .optional()?
        .map(|row| {
            WorldCapabilities::from_flags(
                row.players_connect,
                row.players_write,
                row.game_masters_connect,
                row.gm_character_write,
            )
        })
        .unwrap_or_default())
}

/// [`world_capabilities`] through sqlx (spec 109).
pub async fn world_capabilities_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<WorldCapabilities, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT players_connect, players_write, game_masters_connect, gm_character_write
         FROM world_assistant_capabilities WHERE world_id = $1",
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .map(|row| {
        WorldCapabilities::from_flags(
            row.players_connect,
            row.players_write,
            row.game_masters_connect,
            row.gm_character_write,
        )
    })
    .unwrap_or_default())
}

/// A small time-bounded cache: an entry older than its limit is not served.
pub struct TtlCache<K, V> {
    ttl: Duration,
    entries: Mutex<HashMap<K, (Instant, V)>>,
}

impl<K: Eq + Hash, V: Clone> TtlCache<K, V> {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, key: &K, now: Instant) -> Option<V> {
        let entries = self.entries.lock().ok()?;
        let (at, value) = entries.get(key)?;
        (now.duration_since(*at) < self.ttl).then(|| value.clone())
    }

    pub fn put(&self, key: K, value: V, now: Instant) {
        if let Ok(mut entries) = self.entries.lock() {
            // Keep the map from growing without bound: drop what has expired.
            let ttl = self.ttl;
            entries.retain(|_, (at, _)| now.duration_since(*at) < ttl);
            entries.insert(key, (now, value));
        }
    }

    /// Forget one key at once (the person revoked it here, or a Game Master
    /// changed a capability on this process).
    pub fn forget(&self, key: &K) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(key);
        }
    }
}

#[cfg(test)]
#[path = "grant_tests.rs"]
mod tests;
