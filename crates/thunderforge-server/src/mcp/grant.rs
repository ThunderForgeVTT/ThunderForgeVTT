//! What a live connection may do (spec 107, FR-016–FR-027).
//!
//! A grant is read from the database at each call, behind a five-second
//! cache, so a Game Master turning a capability off is honoured within five
//! seconds (SC-006) without a query per tool call. A connection that ends is
//! forgotten from the cache at once, on every process ([`GrantCaches`],
//! spec 124 R1).

use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::models::strings;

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

/// A world's capabilities; the defaults when it has never set any.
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

impl<K: Eq + Hash, V: Clone> TtlCache<K, V> {
    /// Forget every entry whose value `matches` (spec 124 R1).
    pub fn forget_where(&self, matches: impl Fn(&V) -> bool) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.retain(|_, (_, value)| !matches(value));
        }
    }

    /// Forget everything.
    pub fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }
}

/// The channel an ending connection is announced on, payload its id: sent by
/// the `assistant_connection_ended` triggers at commit (spec 124 R1).
pub const ENDED_CHANNEL: &str = "assistant_connection_ended";

/// This process's cache of live grants, by access-token hash (spec 124 R1).
///
/// Trusted for [`CACHE_FOR`] at most, and less when a connection ends: every
/// ending is announced on [`ENDED_CHANNEL`], and the process's one listener
/// (`network::listener`) forgets the connection here. A request that ends a
/// connection on this process also forgets it at once.
pub struct GrantCaches {
    grants: TtlCache<Vec<u8>, Option<McpGrant>>,
    /// Bumped by every forgetting, so a grant read from the database before
    /// an ending and stored after it is not kept ([`Self::put_if_unchanged`]).
    epoch: AtomicU64,
}

impl Default for GrantCaches {
    fn default() -> Self {
        Self {
            grants: TtlCache::new(CACHE_FOR),
            epoch: AtomicU64::new(0),
        }
    }
}

impl GrantCaches {
    pub fn get(&self, token_hash: &Vec<u8>, now: Instant) -> Option<Option<McpGrant>> {
        self.grants.get(token_hash, now)
    }

    /// Take before reading a grant from the database; pass to
    /// [`Self::put_if_unchanged`].
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Keeps `grant` unless something was forgotten since `epoch`: an ending
    /// that committed while it was being read may be the one forgotten.
    pub fn put_if_unchanged(
        &self,
        epoch: u64,
        token_hash: Vec<u8>,
        grant: Option<McpGrant>,
        now: Instant,
    ) {
        if self.epoch() == epoch {
            self.grants.put(token_hash, grant, now);
        }
    }

    fn bump(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// The connection ended, or lost a world: its next call reads it again.
    pub fn forget_connection(&self, connection_id: Uuid) {
        self.bump();
        self.grants
            .forget_where(|g| g.as_ref().is_some_and(|g| g.connection_id == connection_id));
    }

    /// Every connection of `user_id`'s.
    pub fn forget_user(&self, user_id: Uuid) {
        self.bump();
        self.grants
            .forget_where(|g| g.as_ref().is_some_and(|g| g.user_id == user_id));
    }

    /// Everything: the listener reconnected, and endings sent meanwhile are
    /// lost.
    pub fn forget_all(&self) {
        self.bump();
        self.grants.clear();
    }

    /// One notification's payload: the connection id, or anything else,
    /// which forgets everything rather than guess.
    pub fn heard(&self, payload: &str) {
        match payload.parse::<Uuid>() {
            Ok(id) => self.forget_connection(id),
            Err(_) => self.forget_all(),
        }
    }
}

#[cfg(test)]
#[path = "grant_tests.rs"]
mod tests;
