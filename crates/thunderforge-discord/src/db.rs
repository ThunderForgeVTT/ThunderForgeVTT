//! The companion's Postgres side (spec 123 T012, `contracts/companion.md`
//! section 2): its only line to the server.
//!
//! It connects as a member of `thunderforge_discord` and, on every
//! connection, takes that role (`SET ROLE`), so it holds that role's grants
//! and nothing else even when its login role could do more. It writes
//! requests and its own state row; it reads outcomes, posts and which channel
//! speaks for which world. It never reads world tables (FR-013).
//!
//! One `PgListener` (its own pool of one) hears `discord_outcomes` and
//! `discord_posts`. A notification only wakes; the rows are read by id or
//! cursor, and a poll is the net, so a lost notification loses nothing.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgListener, PgPoolOptions};
use thunderforge_discord_protocol::{
    Outcome, PostKind, PostText, RequestBody, RequestState, channels,
};
use tokio::sync::{Notify, watch};
use uuid::Uuid;

/// The group role the companion acts as.
pub const COMPANION_ROLE: &str = "thunderforge_discord";

/// How the companion's connections name themselves in `pg_stat_activity`.
const APPLICATION_NAME: &str = "thunderforge-discord";

/// A request about to be written.
#[derive(Debug, Clone)]
pub struct NewRequest {
    pub interaction_id: String,
    pub discord_user_id: String,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub body: RequestBody,
}

/// What writing a request did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// A new request, with its id.
    New(Uuid),
    /// That interaction was asked already: a Discord retry (FR-012).
    Retry,
}

/// A post to send, with the channel of the world it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    pub id: i64,
    pub world_id: Uuid,
    pub kind: Option<PostKind>,
    pub text: Option<PostText>,
    /// The world's channel, when it is registered and not broken.
    pub channel_id: Option<String>,
    /// Older than the catch-up window when it was read (US8 scenario 3).
    pub stale: bool,
    /// A direct message to this member instead (an invite, research D13).
    pub recipient: Option<String>,
}

#[derive(Clone)]
pub struct Db {
    pool: PgPool,
}

impl Db {
    /// Connect as `role` (normally [`COMPANION_ROLE`]): every connection
    /// takes it before it is used.
    pub async fn connect(options: PgConnectOptions, role: &str) -> Result<Self, sqlx::Error> {
        let set_role = format!("SET ROLE \"{}\"", role.replace('"', "\"\""));
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .min_connections(0)
            .acquire_timeout(Duration::from_secs(10))
            .after_connect(move |conn, _| {
                let set_role = set_role.clone();
                Box::pin(async move {
                    sqlx::raw_sql(sqlx::AssertSqlSafe(set_role))
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .connect_with(options.application_name(APPLICATION_NAME))
            .await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// For tests that never reach the database: a pool to a port nothing
    /// listens on, which fails fast whenever it is asked.
    #[cfg(test)]
    pub(crate) fn unreachable() -> Self {
        Self {
            pool: PgPoolOptions::new()
                .max_connections(1)
                .min_connections(0)
                .acquire_timeout(Duration::from_millis(200))
                .connect_lazy_with(unreachable_options()),
        }
    }
}

/// Where no database listens (tests).
#[cfg(test)]
pub(crate) fn unreachable_options() -> PgConnectOptions {
    PgConnectOptions::new()
        .host("127.0.0.1")
        .port(1)
        .username("nobody")
        .database("nowhere")
}

impl Db {
    /// Write a request and wake the server. A retried interaction writes
    /// nothing.
    pub async fn ask(&self, request: &NewRequest) -> Result<Asked, sqlx::Error> {
        let id = Uuid::now_v7();
        let inserted = sqlx::query_scalar!(
            "INSERT INTO discord_requests
                 (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (interaction_id) DO NOTHING
             RETURNING id",
            id,
            request.interaction_id,
            request.body.kind().as_str(),
            request.discord_user_id,
            request.guild_id,
            request.channel_id,
            request.body.to_json(),
        )
        .fetch_optional(&self.pool)
        .await?;
        let Some(id) = inserted else {
            return Ok(Asked::Retry);
        };
        sqlx::query!(
            "SELECT pg_notify($1, $2)",
            channels::REQUESTS,
            id.to_string()
        )
        .execute(&self.pool)
        .await?;
        Ok(Asked::New(id))
    }

    /// The request's outcome, once the server has decided it.
    pub async fn outcome(&self, id: Uuid) -> Result<Option<Outcome>, sqlx::Error> {
        let row = sqlx::query!(
            "SELECT state, outcome FROM discord_requests WHERE id = $1",
            id
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.and_then(|row| {
            let decided = matches!(
                RequestState::parse(&row.state),
                Some(RequestState::Done | RequestState::Refused)
            );
            decided
                .then_some(row.outcome)
                .flatten()
                .and_then(|o| serde_json::from_value(o).ok())
        }))
    }

    /// Wait for the request's outcome: woken by `outcomes`, polled every
    /// `poll`, for at most `timeout`. `None` when it never came.
    pub async fn wait_for_outcome(
        &self,
        id: Uuid,
        outcomes: &Notify,
        poll: Duration,
        timeout: Duration,
    ) -> Result<Option<Outcome>, sqlx::Error> {
        let deadline = Instant::now() + timeout;
        loop {
            // Registered before the read, so a notification that lands
            // between the read and the wait still wakes it.
            let notified = outcomes.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(outcome) = self.outcome(id).await? {
                return Ok(Some(outcome));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            tokio::select! {
                _ = notified => {}
                _ = tokio::time::sleep(poll.min(left)) => {}
            }
        }
    }

    /// Posts after `cursor`, oldest first, with their world's channel, each
    /// saying whether it is older than `window`.
    pub async fn posts_after(
        &self,
        cursor: i64,
        limit: i64,
        window: Duration,
    ) -> Result<Vec<Post>, sqlx::Error> {
        let rows = sqlx::query!(
            r#"SELECT p.id, p.world_id, p.kind, p.text, p.recipient_discord_user_id,
                      COALESCE(p.channel_id,
                               CASE WHEN v.state = 'registered' THEN v.channel_id END) AS channel_id,
                      p.created_at < now() - make_interval(secs => $3) AS "stale!"
               FROM discord_posts p
               LEFT JOIN discord_companion_view v ON v.world_id = p.world_id
               WHERE p.id > $1
               ORDER BY p.id
               LIMIT $2"#,
            cursor,
            limit,
            window.as_secs_f64(),
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| Post {
                id: row.id,
                world_id: row.world_id,
                kind: PostKind::parse(&row.kind),
                text: serde_json::from_value(row.text).ok(),
                channel_id: row.channel_id,
                stale: row.stale,
                recipient: row.recipient_discord_user_id,
            })
            .collect())
    }

    /// The newest post's id (0 with none).
    pub async fn newest_post(&self) -> Result<i64, sqlx::Error> {
        Ok(sqlx::query_scalar!("SELECT max(id) FROM discord_posts")
            .fetch_one(&self.pool)
            .await?
            .unwrap_or(0))
    }

    /// The last post sent, as kept in the state row; `None` before the
    /// companion first ran.
    pub async fn post_cursor(&self) -> Result<Option<i64>, sqlx::Error> {
        sqlx::query_scalar!("SELECT post_cursor FROM discord_companion_state WHERE id = 1")
            .fetch_optional(&self.pool)
            .await
    }

    /// Keep `cursor` as the last post sent. Never moves back.
    pub async fn save_post_cursor(&self, cursor: i64) -> Result<(), sqlx::Error> {
        sqlx::query!(
            "INSERT INTO discord_companion_state (id, post_cursor) VALUES (1, $1)
             ON CONFLICT (id) DO UPDATE
             SET post_cursor = GREATEST(discord_companion_state.post_cursor, EXCLUDED.post_cursor)",
            cursor
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The companion is alive: when, as which application, in which servers,
    /// and its last error per server (fixed reasons).
    /// The servers a world is registered in: only there does the state row
    /// name roles and members, and are role losses reported (research D13).
    pub async fn registered_guilds(
        &self,
    ) -> Result<std::collections::BTreeSet<String>, sqlx::Error> {
        Ok(sqlx::query_scalar!(
            r#"SELECT DISTINCT guild_id AS "guild_id!" FROM discord_companion_view"#
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .collect())
    }

    /// Every linked Discord account (only the id; research D2).
    pub async fn linked_accounts(&self) -> Result<std::collections::BTreeSet<String>, sqlx::Error> {
        Ok(
            sqlx::query_scalar!("SELECT discord_user_id FROM discord_links")
                .fetch_all(&self.pool)
                .await?
                .into_iter()
                .collect(),
        )
    }

    pub async fn heartbeat(
        &self,
        application_name: Option<&str>,
        guilds: &Value,
        errors: &Value,
    ) -> Result<(), sqlx::Error> {
        sqlx::query!(
            "INSERT INTO discord_companion_state (id, last_seen_at, application_name, guilds, errors)
             VALUES (1, now(), $1, $2, $3)
             ON CONFLICT (id) DO UPDATE
             SET last_seen_at = now(),
                 application_name = EXCLUDED.application_name,
                 guilds = EXCLUDED.guilds,
                 errors = EXCLUDED.errors",
            application_name,
            guilds,
            errors,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// What the companion's listener wakes.
#[derive(Clone, Default)]
pub struct Wakes {
    /// Every waiter, on any outcome: each checks its own request.
    pub outcomes: Arc<Notify>,
    /// The post loop.
    pub posts: Arc<Notify>,
}

impl Wakes {
    fn all(&self) {
        self.outcomes.notify_waiters();
        self.posts.notify_one();
    }
}

/// Hold the companion's one `LISTEN` connection until `stop`, waking
/// `wakes`. A lost connection is retried with a backoff; each (re)connect
/// wakes everything once, since notifications sent meanwhile are gone.
pub async fn run_listener(
    options: PgConnectOptions,
    wakes: Wakes,
    mut stop: watch::Receiver<bool>,
) {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .min_connections(0)
        .max_lifetime(None)
        .idle_timeout(None)
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy_with(options.application_name(APPLICATION_NAME));
    let mut retry = Duration::from_secs(1);
    let mut failing = false;
    loop {
        if *stop.borrow() {
            return;
        }
        let connected = async {
            let mut listener = PgListener::connect_with(&pool).await?;
            listener
                .listen_all([channels::OUTCOMES, channels::POSTS])
                .await?;
            Ok::<_, sqlx::Error>(listener)
        }
        .await;
        let mut listener = match connected {
            Ok(listener) => listener,
            Err(err) => {
                if !failing {
                    tracing::warn!(error = %err, "the companion's listener could not connect; polling meanwhile");
                    failing = true;
                }
                tokio::select! {
                    _ = tokio::time::sleep(retry) => {}
                    _ = stop.changed() => return,
                }
                retry = (retry * 2).min(Duration::from_secs(30));
                continue;
            }
        };
        if std::mem::take(&mut failing) {
            tracing::info!("the companion's listener is connected again");
        }
        retry = Duration::from_secs(1);
        wakes.all();
        loop {
            tokio::select! {
                _ = stop.changed() => return,
                received = listener.try_recv() => match received {
                    Ok(Some(n)) if n.channel() == channels::POSTS => wakes.posts.notify_one(),
                    Ok(Some(_)) => wakes.outcomes.notify_waiters(),
                    Ok(None) => wakes.all(),
                    Err(err) => {
                        tracing::warn!(error = %err, "the companion's listener lost its connection");
                        failing = true;
                        break;
                    }
                },
            }
        }
    }
}
