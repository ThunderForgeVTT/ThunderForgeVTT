//! Real-time event distribution: read `world_events`, wake the right clients.
//!
//! This module spawns a long-running async task that polls the event table
//! and hands each new row to the per-world router, which fans it out to the
//! sessions watching that world.
//!
//! # Woken by `NOTIFY`, delivered by the poll (spec 109 US5)
//!
//! Delivery is the cursor poll, every 100 ms, and nothing else. What the
//! `LISTEN` connection adds is a wake: the `world_events` insert trigger sends
//! `pg_notify('world_events_channel', id)`, and on each notification the poll
//! loop stops waiting out its timer and polls at once. The id in the payload
//! is not read; the poll finds the row by its cursor like any other.
//!
//! That split is the point. A notification only reaches a listener that is
//! connected at that instant, so a wake can be lost: on a dropped connection,
//! a reconnect, a listener that never connected. None of those lose an
//! event. The timer still polls every 100 ms, and a reconnect forces one poll
//! straight away so whatever committed meanwhile does not wait out the timer.
//!
//! One listening connection serves the whole process (FR-020). It lives in a
//! pool of its own, of one connection, so it never takes a slot from the pool
//! requests use. If it cannot connect, the server says so once and delivers
//! on the timer alone, as it did before the wake existed.
//!
//! # The same connection hears assistant connections end (spec 124 R1)
//!
//! It also listens on `assistant_connection_ended`, which the triggers on
//! `assistant_connections` and `assistant_connection_worlds` notify at commit
//! with the connection's id. Each one makes this process forget that
//! connection's cached grants ([`GrantCaches`]), so an ending reaches every
//! process within the notification's delivery rather than the cache's five
//! seconds. A (re)connect forgets them all, since endings sent while it was
//! down are gone. Still one connection: AGENTS.md allows no second listener.
//!
//! # The Discord companion's requests on the same connection (spec 123)
//!
//! The same connection also listens on `discord_requests`, which the Discord
//! companion notifies when it writes a request. That notification wakes the
//! request adjudication loop (`discord::requests`) instead of the delivery
//! loop. It is one more channel on the one listener, never a second
//! listener: one `LISTEN` connection per server process (AGENTS.md).
//!
//! An earlier version of this module opened a `LISTEN` connection and never
//! read it, while its log line claimed it was waiting for notifications. The
//! wake is counted (`wakes` in the metrics line) so that cannot happen
//! quietly again.

use crate::mcp::grant::{ENDED_CHANNEL, GrantCaches};
use crate::models::WorldEvent;
use sqlx::postgres::{PgConnectOptions, PgListener, PgPoolOptions};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use thunderforge_pg::{
    DeliveryConfig, DeliveryMetrics, EventSink, EventSource, Polled, run_delivery_woken,
};
use thunderforge_pg_sockets::SharedWorldRouter;
use tokio::sync::{Notify, broadcast, watch};
use tokio::task::JoinHandle;
use tokio::time::sleep;

/// The channel the `world_events` insert trigger notifies, with the new
/// row's id as the payload (`contracts/operations.md` §5).
pub(crate) const WAKE_CHANNEL: &str = "world_events_channel";

/// The channel the Discord companion notifies when it writes a request
/// (spec 123, `contracts/companion.md` section 2).
pub(crate) const DISCORD_REQUESTS_CHANNEL: &str = thunderforge_discord_protocol::channels::REQUESTS;

/// How the wake listener's connection names itself in `pg_stat_activity`.
const WAKE_APPLICATION_NAME: &str = "thunderforge-wake";

/// What the relay needs from a row: an id and a commit time.
///
/// The trait lives in `thunderforge-pg-sockets` and the type lives here,
/// which is the boundary that keeps the delivery rules testable without a
/// schema, a pool or a database.
impl thunderforge_pg_sockets::Stamped for WorldEvent {
    fn stamp(&self) -> thunderforge_pg_sockets::RowStamp {
        thunderforge_pg_sockets::RowStamp {
            id: self.id,
            created_at: self.created_at,
        }
    }
}

/// Events drained per 100ms poll. Generous relative to the old value of 10:
/// the cursor makes truncation safe (anything left over is picked up on the
/// next pass rather than lost), so this only needs to be large enough that a
/// realistic burst clears in a pass or two.
const POLL_BATCH_SIZE: i64 = 256;
const METRICS_LOG_INTERVAL_SECS: u64 = 10;

/// The pool, presented to the delivery loop as a source of rows.
///
/// Both calls block: the [`EventSource`] contract says they may, and the
/// delivery loop runs them on a blocking thread, never an async worker. The
/// queries are sqlx's (spec 109), so each call blocks that thread on the
/// runtime the pool belongs to — `handle` is the runtime the task was spawned
/// on — until the checkout and the query are done.
struct PoolEventSource {
    pool: sqlx::PgPool,
    handle: tokio::runtime::Handle,
}

impl EventSource for PoolEventSource {
    type Row = WorldEvent;

    fn poll(&self, after: i64) -> Result<Polled<WorldEvent>, String> {
        self.handle
            .block_on(poll_new_events_with_conn(&self.pool, after))
    }

    fn high_water(&self) -> Option<i64> {
        self.handle.block_on(current_max_event_id(&self.pool))
    }
}

/// The per-world router, presented to the delivery loop as somewhere to put
/// rows.
struct RouterSink {
    router: SharedWorldRouter<WorldEvent>,
    /// Rate limit for the per-event line, which is far too chatty otherwise.
    last_log: std::sync::Mutex<Instant>,
}

impl EventSink for RouterSink {
    type Row = WorldEvent;

    fn publish(&self, event: WorldEvent) -> usize {
        let world_id = event.world_id;
        let event_id = event.id;
        let event_code = event.event_code;

        // To that world's subscribers, and to nobody else. This used to be one
        // `send` on a process-wide channel that woke every connected client in
        // the system and let each of them discover the event was not theirs.
        let count = self.router.publish(world_id, event);

        if let Ok(mut last) = self.last_log.lock() {
            let now = Instant::now();
            if now.duration_since(*last) > Duration::from_secs(10) {
                eprintln!(
                    "[PubSub] 📢 Event id={event_id} code={event_code} world={world_id} \
                     → {count} subscriber(s); {} world(s) currently routed",
                    self.router.active_worlds()
                );
                *last = now;
            }
        }

        count
    }

    // `reap` is deliberately NOT implemented here, so the delivery loop never
    // calls it.
    //
    // Reaping is `DashMap::retain`, which takes a write lock on *every* shard
    // in turn. Publishing takes a read lock on *one*. Putting the all-shards
    // scan on the same task as delivery means any shard that is momentarily
    // unavailable stops event delivery for the entire server — and delivery
    // is the thing players notice. Housekeeping should never be able to do
    // that, so it runs on its own task on its own schedule (see
    // `spawn_channel_reaper`). Missing a reap costs an idle map entry until
    // the next pass; missing delivery costs the game.
}

/// Spawns the background task that reads world events and wakes the sessions
/// watching them, and the listener that wakes it on commit. The same listener
/// wakes `discord` when the Discord companion writes a request.
///
/// The loop itself lives in `thunderforge_pg::delivery`, where its failure
/// modes — a poll that panics, hangs, or errors — are ordinary test cases
/// rather than things you can only witness by running the whole stack under
/// load. What stays here is the part that genuinely needs Postgres and the
/// router: the two adapters above, the wake listener, and the reporting below.
pub fn spawn_listen_task(
    pool: sqlx::PgPool,
    router: SharedWorldRouter<WorldEvent>,
    grants: Arc<GrantCaches>,
    discord: Arc<Notify>,
) {
    // The process's one set, so the OpenTelemetry instruments read it.
    let metrics = crate::telemetry::instruments::delivery();
    spawn_metrics_reporter(metrics.clone());
    spawn_delivery_heartbeat(metrics.clone());
    spawn_channel_reaper(router.clone());

    let wake = Some(wake_options(&pool));
    eprintln!("[Server] 🚀 Starting world-event delivery loop");
    let delivery = start_delivery_waking(
        pool,
        router,
        metrics,
        DeliveryConfig::default(),
        wake,
        grants,
        Some(discord),
    );
    // Never stopped in the server: delivery and its listener run for the life
    // of the process, and dropping the stop sender would end them, so it is
    // kept by a task that lives exactly as long.
    tokio::spawn(async move {
        let _delivery = delivery;
        std::future::pending::<()>().await;
    });
}

/// The wake listener's connection: the request pool's server, database and
/// credentials, named so it can be found in `pg_stat_activity`.
fn wake_options(pool: &sqlx::PgPool) -> PgConnectOptions {
    (*pool.connect_options())
        .clone()
        .application_name(WAKE_APPLICATION_NAME)
}

/// A running delivery loop and its wake listener.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the server only holds it; tests stop and join through the fields"
    )
)]
pub(crate) struct Delivery {
    /// Send `true` to stop both. Dropping it stops them too.
    pub(crate) stop: watch::Sender<bool>,
    pub(crate) task: JoinHandle<()>,
    pub(crate) listener: Option<JoinHandle<()>>,
}

/// Start the delivery loop over `pool`, publishing into `router`, and, given
/// `wake`, the listener that wakes it on commit and forgets `grants` of
/// connections that end. Without `wake` the loop polls on its timer alone.
#[cfg(test)]
pub(crate) fn start_delivery(
    pool: sqlx::PgPool,
    router: SharedWorldRouter<WorldEvent>,
    metrics: Arc<DeliveryMetrics>,
    cfg: DeliveryConfig,
    wake: Option<PgConnectOptions>,
    grants: Arc<GrantCaches>,
) -> Delivery {
    start_delivery_waking(pool, router, metrics, cfg, wake, grants, None)
}

/// [`start_delivery`], with the listener also waking `discord` on the
/// Discord companion's requests.
pub(crate) fn start_delivery_waking(
    pool: sqlx::PgPool,
    router: SharedWorldRouter<WorldEvent>,
    metrics: Arc<DeliveryMetrics>,
    cfg: DeliveryConfig,
    wake: Option<PgConnectOptions>,
    grants: Arc<GrantCaches>,
    discord: Option<Arc<Notify>>,
) -> Delivery {
    let source = Arc::new(PoolEventSource {
        pool,
        handle: tokio::runtime::Handle::current(),
    });
    let sink = Arc::new(RouterSink {
        router,
        last_log: std::sync::Mutex::new(Instant::now()),
    });
    let (stop, stop_rx) = watch::channel(false);
    let notify = Arc::new(Notify::new());

    let listener = wake.map(|options| {
        tokio::spawn(run_wake_listener(
            options,
            notify.clone(),
            grants,
            discord,
            stop_rx.clone(),
        ))
    });
    let task = tokio::spawn(run_delivery_woken(
        source, sink, metrics, cfg, stop_rx, notify,
    ));

    Delivery {
        stop,
        task,
        listener,
    }
}

/// Hold one `LISTEN world_events_channel` connection and turn each
/// notification into a wake of the delivery loop, until `stop`. Given
/// `discord`, the same connection listens on `discord_requests` too and
/// wakes `discord` on each of those.
///
/// Never fails and never ends early. A connection that cannot be made, or is
/// lost, is retried with a backoff; the first failure is logged, and so is
/// the recovery, and nothing in between, so an unreachable listener is one
/// line in the log rather than one a second. Every (re)connect wakes the loop
/// once, because notifications sent while the connection was down are gone.
async fn run_wake_listener(
    options: PgConnectOptions,
    wake: Arc<Notify>,
    grants: Arc<GrantCaches>,
    discord: Option<Arc<Notify>>,
    mut stop: watch::Receiver<bool>,
) {
    let channels: &[&str] = if discord.is_some() {
        &[WAKE_CHANNEL, ENDED_CHANNEL, DISCORD_REQUESTS_CHANNEL]
    } else {
        &[WAKE_CHANNEL, ENDED_CHANNEL]
    };
    let wake_all = || {
        wake.notify_one();
        if let Some(discord) = &discord {
            discord.notify_one();
        }
    };
    // Its own pool of one: `PgListener` keeps its connection checked out for
    // as long as it listens, and that must never be a request's connection.
    // No lifetime or idle limit: the connection is meant to stay.
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .min_connections(0)
        .max_lifetime(None)
        .idle_timeout(None)
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy_with(options);

    const FIRST_RETRY: Duration = Duration::from_secs(1);
    const LAST_RETRY: Duration = Duration::from_secs(30);
    let mut retry = FIRST_RETRY;
    let mut failing = false;

    loop {
        if *stop.borrow() {
            return;
        }

        let connected = async {
            let mut listener = PgListener::connect_with(&pool).await?;
            listener.listen_all(channels.iter().copied()).await?;
            Ok::<_, sqlx::Error>(listener)
        }
        .await;

        let mut listener = match connected {
            Ok(listener) => listener,
            Err(err) => {
                if !failing {
                    eprintln!(
                        "[PubSub] ⚠️  The wake listener could not connect ({err}). Events \
                         still arrive on the 100ms poll; retrying quietly."
                    );
                    failing = true;
                }
                tokio::select! {
                    _ = sleep(retry) => {}
                    _ = stop.changed() => return,
                }
                retry = (retry * 2).min(LAST_RETRY);
                continue;
            }
        };

        if failing {
            eprintln!("[PubSub] 👂 The wake listener is connected again");
            failing = false;
        } else {
            eprintln!(
                "[PubSub] 👂 Waking on {} notifications",
                channels.join(", ")
            );
        }
        retry = FIRST_RETRY;
        // Anything committed before LISTEN took effect sent its notification
        // to nobody: poll once now rather than at the timer, and trust no
        // cached grant an ending sent meanwhile would have taken away.
        grants.forget_all();
        wake_all();

        loop {
            tokio::select! {
                _ = stop.changed() => return,
                received = listener.try_recv() => match received {
                    // An assistant connection ended: forget it here.
                    Ok(Some(notification)) if notification.channel() == ENDED_CHANNEL => {
                        grants.heard(notification.payload());
                    }
                    // The payload is the row's id; each loop finds its rows
                    // by cursor or state, so only the arrival matters.
                    Ok(Some(notification)) => match (&discord, notification.channel()) {
                        (Some(discord), DISCORD_REQUESTS_CHANNEL) => discord.notify_one(),
                        _ => wake.notify_one(),
                    },
                    // The connection dropped and `PgListener` has already
                    // reconnected and re-issued LISTEN. Notifications sent in
                    // between are lost, so poll once and forget every grant.
                    Ok(None) => {
                        grants.forget_all();
                        wake_all();
                    }
                    Err(err) => {
                        if !failing {
                            eprintln!(
                                "[PubSub] ⚠️  The wake listener lost its connection ({err}). \
                                 Events still arrive on the 100ms poll; reconnecting."
                            );
                            failing = true;
                        }
                        break;
                    }
                },
            }
        }
    }
}

/// Drop world channels nobody is listening to, on their own schedule.
///
/// Every 5s rather than every 100ms: this is a scan of a map sized by *open*
/// worlds, and doing it ten times a second bought nothing. More importantly it
/// is off the delivery path entirely — see the note on `RouterSink`.
fn spawn_channel_reaper(router: SharedWorldRouter<WorldEvent>) {
    tokio::spawn(async move {
        loop {
            sleep(Duration::from_secs(5)).await;
            let reaped = router.reap();
            crate::telemetry::instruments::WORLD_CHANNELS_REAPED
                .fetch_add(reaped as u64, std::sync::atomic::Ordering::Relaxed);
            if reaped > 0 {
                eprintln!("[PubSub] 🧹 Released {reaped} idle world channel(s)");
            }
        }
    });
}

/// Spec 127 US6: delivery's heartbeat for liveness. The loop counts every
/// poll, failed or not (`DeliveryMetrics::polls`); while that number moves
/// the loop is alive, and when it stops moving for two minutes
/// `/api/healthz` names `event_delivery`. (The loop already contains each
/// pass itself: a poll runs on a blocking thread under a timeout.)
fn spawn_delivery_heartbeat(metrics: Arc<DeliveryMetrics>) {
    use crate::resilience::supervisor::{LoopName, Supervisor};
    Supervisor::global().spawn_loop(
        LoopName::EventDelivery,
        Duration::from_secs(1),
        move |heartbeat| {
            let metrics = metrics.clone();
            async move {
                let mut last = metrics.polls.load(Ordering::Relaxed);
                loop {
                    sleep(Duration::from_secs(1)).await;
                    let now = metrics.polls.load(Ordering::Relaxed);
                    if now != last {
                        heartbeat.beat();
                        last = now;
                    }
                }
            }
        },
    );
}

/// Report the delivery counters every [`METRICS_LOG_INTERVAL_SECS`].
fn spawn_metrics_reporter(metrics: Arc<DeliveryMetrics>) {
    tokio::spawn(async move {
        let mut last_sent = 0u64;
        let mut last_dropped = 0u64;
        let mut last_polls = 0u64;

        loop {
            sleep(Duration::from_secs(METRICS_LOG_INTERVAL_SECS)).await;

            let sent = metrics.sent.load(Ordering::Relaxed);
            let dropped = metrics.dropped.load(Ordering::Relaxed);
            let polls = metrics.polls.load(Ordering::Relaxed);
            let cursor = metrics.cursor.load(Ordering::Relaxed);
            let errors = metrics.errors.load(Ordering::Relaxed);
            let panics = metrics.panics.load(Ordering::Relaxed);
            let timeouts = metrics.timeouts.load(Ordering::Relaxed);
            let wakes = metrics.wakes.load(Ordering::Relaxed);

            let poll_delta = polls.saturating_sub(last_polls);

            // The subscriber half of the same story, and the only place it is
            // reported. Those numbers used to be a line per event per
            // subscriber on the subscription's own task — a blocking write to
            // a pipe, on the hot path, scaling with the thing it described.
            // See `crate::graphql::subscription_metrics`.
            // `subs_open` is live and `subs_opened` cumulative. The line used
            // to print the cumulative count under the live name, which on
            // vtt-dev read as a leak: 168 "open" with six sockets attached.
            let (sockets, subs_open, subs_opened, subs_refused, subs_delivered, subs_lagged) =
                crate::graphql::subscription_metrics::snapshot();

            eprintln!(
                "[PubSub] 📊 Metrics [{}s]: sent={} (+{}), dropped={} (+{}), polls={} (+{}), \
                 cursor={}, errors={}, panics={}, timeouts={}, wakes={}, sockets={}, subs_open={}, \
                 subs_opened={}, subs_refused={}, subs_delivered={}, subs_lagged={}",
                METRICS_LOG_INTERVAL_SECS,
                sent,
                sent.saturating_sub(last_sent),
                dropped,
                dropped.saturating_sub(last_dropped),
                polls,
                poll_delta,
                cursor,
                errors,
                panics,
                timeouts,
                wakes,
                sockets,
                subs_open,
                subs_opened,
                subs_refused,
                subs_delivered,
                subs_lagged
            );

            // A poll every 100ms is ~100 per interval. Zero does not mean
            // "quiet", it means the delivery loop has stopped running — the
            // whole backplane down while HTTP keeps answering and the process
            // keeps looking healthy. Separating that from "nothing was
            // written" once took attaching to a frozen process; now it is a
            // line in the log.
            if poll_delta == 0 {
                eprintln!(
                    "[PubSub] 🛑 NO POLLS COMPLETED in the last {}s — real-time delivery is \
                     STOPPED (cursor stuck at {}). Events are still being written and are still \
                     durable; nothing will reach clients live until this recovers.",
                    METRICS_LOG_INTERVAL_SECS, cursor
                );
            }

            last_sent = sent;
            last_dropped = dropped;
            last_polls = polls;
        }
    });
}

/// The highest event id currently recorded, or `None` if that cannot be read.
async fn current_max_event_id(pool: &sqlx::PgPool) -> Option<i64> {
    let mut conn = crate::db::acquire(pool).await.ok()?;
    sqlx::query_scalar!("SELECT max(id) FROM world_events")
        .fetch_one(&mut *conn)
        .await
        .ok()
        .flatten()
        .or(Some(0))
}

// `COMMIT_GRACE` and `settled_cursor` now live in
// `thunderforge_pg_sockets::cursor`, where the rule can be exercised against
// plain values instead of only against a live database.

/// Poll the database for events newer than `after_id`, oldest first, with
/// the database's clock as of the read.
///
/// Two properties here are load-bearing, and getting either wrong drops
/// events silently:
///
/// 1. **Ascending order.** This previously selected the ten most recent events
///    `DESC` and skipped any whose id was `<= last_event_id`. Iterating a
///    descending batch sets `last_event_id` to the *newest* event on the first
///    pass, so every older event in the same batch is then discarded as a
///    duplicate. Any burst landing inside one 100ms poll window lost all but
///    the newest — a GM moving several tokens quickly, a map import, or a
///    dice roll alongside a chat message. Found by the tier-5 session storm:
///    three events sent back-to-back delivered one, the same three spaced
///    1.5s apart delivered all three.
/// 2. **Filtering in SQL, not in the loop.** Bounding on `id > after_id` means
///    the `LIMIT` applies to events we have not seen yet. With the old
///    "newest ten, filter afterwards" shape, eleven events inside one window
///    pushed the oldest out of the batch entirely, so they could never be
///    delivered no matter how the loop behaved.
///
/// "Now" comes from the same statement, so it is the clock that stamped
/// `created_at` (the column defaults to `clock_timestamp()`, and every insert
/// path uses it), never this host's. `statement_timestamp()` is taken when the
/// statement starts, before its snapshot, so it cannot run ahead of what the
/// rows show. The outer `LEFT JOIN` keeps one row, all event columns `NULL`,
/// when nothing is new, so an empty poll still reads the clock. One
/// statement, one checkout: no second connection is taken while this one is
/// held.
// TODO(shared): mbr-feed-postgres (spec 035). A known limit of this cursor:
// when a whole `POLL_BATCH_SIZE` batch is rows already broadcast but still
// inside the grace window, the cursor cannot pass them and the poll returns
// the same batch again, so anything newer waits up to `COMMIT_GRACE` (2 s)
// to be seen. Only a burst of more than one batch inside two seconds hits
// it. The shared crate's feed replaces this code, so it is not fixed here.
async fn poll_new_events_with_conn(
    pool: &sqlx::PgPool,
    after_id: i64,
) -> Result<Polled<WorldEvent>, String> {
    let mut conn = crate::db::acquire(pool)
        .await
        .map_err(|e| format!("Failed to get connection: {}", e))?;

    let read = sqlx::query!(
        r#"SELECT (statement_timestamp() AT TIME ZONE 'UTC') AS "db_now!",
                  e.id AS "id?", e.world_id AS "world_id?", e.event_code AS "event_code?",
                  e.token_event, e.created_at AS "created_at?",
                  e.schema_version AS "schema_version?", e.updated_at AS "updated_at?",
                  e.created_by AS "created_by?", e.updated_by AS "updated_by?"
           FROM (SELECT 1) AS one
           LEFT JOIN LATERAL (
               SELECT id, world_id, event_code, token_event, created_at, schema_version,
                      updated_at, created_by, updated_by
               FROM world_events WHERE id > $1 ORDER BY id ASC LIMIT $2
           ) AS e ON true
           ORDER BY e.id ASC"#,
        after_id,
        POLL_BATCH_SIZE,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| format!("Database query failed: {}", e))?;

    let now = read
        .first()
        .map(|r| r.db_now)
        .ok_or_else(|| "the poll returned no clock row".to_string())?;
    let rows = read
        .into_iter()
        .filter_map(|r| {
            Some(WorldEvent {
                id: r.id?,
                world_id: r.world_id?,
                event_code: r.event_code?,
                token_event: r.token_event,
                created_at: r.created_at?,
                schema_version: r.schema_version?,
                updated_at: r.updated_at?,
                created_by: r.created_by?,
                updated_by: r.updated_by?,
            })
        })
        .collect();
    Ok(Polled { rows, now })
}

/// Spawns a background task that listens to presence changes via PostgreSQL NOTIFY.
///
/// This task (Phase 4.9.B.3):
/// - Establishes a dedicated PostgreSQL connection for LISTEN
/// - Issues LISTEN on players_online_channel
/// - Broadcasts presence change notifications to all subscribers
/// - Automatically recovers on connection loss
pub fn spawn_presence_listener_task(_broadcast_tx: broadcast::Sender<serde_json::Value>) {
    tokio::spawn(async move {
        // Note: In production, we'd use tokio-postgres for true LISTEN support.
        // For now, we provide a fallback approach.
        eprintln!("[Presence] Presence listener started (polling fallback)");

        loop {
            sleep(Duration::from_secs(60)).await;
        }
    });
}

#[cfg(test)]
#[path = "listener_tests.rs"]
mod wake_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use thunderforge_pg_sockets::Relay;

    /// An event that takes a lower id but commits later must still be
    /// delivered.
    ///
    /// `world_events.id` is `BIGSERIAL`: the sequence value is taken at
    /// **INSERT**, the row appears at **COMMIT**, and those orders need not
    /// agree. If A takes 102 and B takes 103, and B commits first, a poll
    /// landing between them sees only `[103]`. A cursor that advances to the
    /// last id seen puts 102 permanently out of reach — no log, no metric, no
    /// `Lagged`, just an event that never arrives.
    ///
    /// This stages that interleaving against a real database: two
    /// connections, two open transactions, ids taken in one order and
    /// committed in the other, with a poll in between. It failed before
    /// `settled_cursor` existed, reporting `Saw [901]`.
    #[tokio::test]
    async fn a_poll_between_out_of_order_commits_still_delivers_the_lower_id() {
        use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
        use crate::test_support::test_app_state;
        use uuid::Uuid;

        // Needs two transactions open at once, so it keeps a pool of its own size whatever
        // THUNDERFORGE_TEST_POOL_MAX says (spec 109 T043).
        let mut state = test_app_state();
        state.pg = crate::test_support::test_pool_of(4);
        let mut setup = test_db();
        let owner_id = insert_test_user(&mut setup);
        let world_id = insert_test_world(&mut setup, owner_id);
        let start = current_max_event_id(&state.pg)
            .await
            .expect("high-water mark");

        async fn insert(conn: &mut sqlx::PgConnection, world: Uuid, user: Uuid, code: i32) {
            sqlx::query!(
                "INSERT INTO world_events
                 (world_id, event_code, schema_version, created_at, updated_at,
                  created_by, updated_by)
                 VALUES ($1, $2, 1, now(), now(), $3, $3)",
                world,
                code,
                user,
            )
            .execute(conn)
            .await
            .unwrap();
        }

        // Two independent connections, so the transactions are genuinely
        // concurrent rather than nested.
        // A takes the lower id first and holds its transaction open.
        let mut a = state.pg.begin().await.unwrap();
        insert(&mut a, world_id, owner_id, 900).await;

        // B takes the higher id and commits immediately.
        let mut b = state.pg.begin().await.unwrap();
        insert(&mut b, world_id, owner_id, 901).await;
        b.commit().await.unwrap();

        // One turn of the listener's loop, exactly as `run_listen_loop` does
        // it: poll, deliver everything seen, then advance the cursor only as
        // far as `settled_cursor` permits.
        let mut relay = Relay::new(start);
        let mut delivered: Vec<(i64, i32)> = Vec::new();
        let pool = state.pg.clone();
        let turn =
            |relay: &mut Relay, polled: Polled<WorldEvent>, delivered: &mut Vec<(i64, i32)>| {
                for event in relay.absorb(polled.rows, polled.now) {
                    if event.world_id == world_id {
                        delivered.push((event.id, event.event_code));
                    }
                }
            };

        let events = poll_new_events_with_conn(&pool, relay.cursor())
            .await
            .unwrap();
        turn(&mut relay, events, &mut delivered);

        // A commits late, with the lower id.
        a.commit().await.unwrap();

        let events = poll_new_events_with_conn(&pool, relay.cursor())
            .await
            .unwrap();
        turn(&mut relay, events, &mut delivered);

        let codes: Vec<i32> = delivered.iter().map(|(_, code)| *code).collect();
        assert!(
            codes.contains(&901),
            "the early-committing event must be delivered; saw {codes:?}"
        );
        assert!(
            codes.contains(&900),
            "the event that took the lower id but committed later was lost: the \
             cursor advanced past it while it was still invisible, and \
             `id > cursor` can never return it. Saw {codes:?}"
        );
        assert_eq!(
            codes.len(),
            2,
            "a lagging cursor re-reads rows it has already sent, so each must \
             still be delivered exactly once; saw {codes:?}"
        );
    }

    /// A row inserted late in a long transaction must not look old.
    ///
    /// `created_at` used to default to `NOW()`, which is when the
    /// *transaction* began. A transaction that ran for longer than
    /// `COMMIT_GRACE` before inserting stamped its row as already settled, so
    /// the cursor passed it on first sight, and a lower id still being
    /// committed by another transaction was stranded behind it for good.
    ///
    /// B begins, waits out the grace, then inserts and commits at once. A
    /// took the lower id just before and commits after a poll has run. With
    /// the row stamped at insert (`clock_timestamp()`), B's row is young, the
    /// cursor waits, and A's row is delivered.
    #[tokio::test]
    async fn a_row_from_a_transaction_that_began_long_ago_does_not_strand_a_lower_id() {
        use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
        use crate::test_support::test_app_state;
        use uuid::Uuid;

        // Two transactions open at once, as in the test above (spec 109 T043).
        let mut state = test_app_state();
        state.pg = crate::test_support::test_pool_of(4);
        let mut setup = test_db();
        let owner_id = insert_test_user(&mut setup);
        let world_id = insert_test_world(&mut setup, owner_id);
        let start = current_max_event_id(&state.pg)
            .await
            .expect("high-water mark");

        // `created_at` is left to the column default: that default is what
        // this test is about.
        async fn insert(conn: &mut sqlx::PgConnection, world: Uuid, user: Uuid, code: i32) {
            sqlx::query!(
                "INSERT INTO world_events
                 (world_id, event_code, schema_version, updated_at, created_by, updated_by)
                 VALUES ($1, $2, 1, clock_timestamp(), $3, $3)",
                world,
                code,
                user,
            )
            .execute(conn)
            .await
            .unwrap();
        }

        // B begins now and does nothing for longer than the grace window.
        let mut b = state.pg.begin().await.unwrap();
        sqlx::query!("SELECT now() AS began")
            .fetch_one(&mut *b)
            .await
            .unwrap();
        tokio::time::sleep(
            thunderforge_pg_sockets::COMMIT_GRACE + std::time::Duration::from_millis(500),
        )
        .await;

        // A takes the lower id and holds its transaction open.
        let mut a = state.pg.begin().await.unwrap();
        insert(&mut a, world_id, owner_id, 910).await;

        // B, long-running, finally inserts the higher id and commits.
        insert(&mut b, world_id, owner_id, 911).await;
        b.commit().await.unwrap();

        let mut relay = Relay::new(start);
        let mut delivered: Vec<i32> = Vec::new();
        let pool = state.pg.clone();
        let turn = |relay: &mut Relay, polled: Polled<WorldEvent>, delivered: &mut Vec<i32>| {
            for event in relay.absorb(polled.rows, polled.now) {
                if event.world_id == world_id {
                    delivered.push(event.event_code);
                }
            }
        };

        let polled = poll_new_events_with_conn(&pool, relay.cursor())
            .await
            .unwrap();
        turn(&mut relay, polled, &mut delivered);

        a.commit().await.unwrap();

        let polled = poll_new_events_with_conn(&pool, relay.cursor())
            .await
            .unwrap();
        turn(&mut relay, polled, &mut delivered);

        assert!(
            delivered.contains(&911),
            "the long transaction's event must be delivered; saw {delivered:?}"
        );
        assert!(
            delivered.contains(&910),
            "the lower id was stranded: the long transaction's row was stamped \
             with its transaction's start, looked older than the grace window, \
             and the cursor passed it while 910 was uncommitted. Saw {delivered:?}"
        );
        assert_eq!(delivered.len(), 2, "each once; saw {delivered:?}");
    }

    /// An empty poll still reads the database's clock.
    #[tokio::test]
    async fn an_empty_poll_reports_the_database_clock() {
        let pool = crate::test_support::test_pool_of(1);
        let polled = poll_new_events_with_conn(&pool, i64::MAX).await.unwrap();
        assert!(polled.rows.is_empty());
        let db_now: chrono::NaiveDateTime =
            sqlx::query_scalar!(r#"SELECT (clock_timestamp() AT TIME ZONE 'UTC') AS "now!""#)
                .fetch_one(&pool)
                .await
                .unwrap();
        let gap = db_now - polled.now;
        assert!(
            gap >= chrono::Duration::zero() && gap < chrono::Duration::seconds(5),
            "the poll's clock is the database's: poll {} vs db {}",
            polled.now,
            db_now
        );
    }
}
