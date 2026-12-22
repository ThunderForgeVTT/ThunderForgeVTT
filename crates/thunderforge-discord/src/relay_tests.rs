//! Spec 123 T014: the companion against the fake gateway and the checkout's
//! database, with the test playing the server.
//!
//! - A retried interaction id is one request.
//! - An outcome is replied to once.
//! - A restart resumes posts from the cursor without repeats.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use thunderforge_discord_protocol::{
    Outcome, PostKind, PostText, RefusalReason, RequestBody, RollBody, channels,
};
use tokio::sync::watch;
use uuid::Uuid;

use crate::db::{Wakes, run_listener};
use crate::fake::{FakeGateway, Sent};
use crate::gateway::{Interaction, Reply};
use crate::relay::{NO_ANSWER, Relay, RelayConfig, Relayed, TAKING_LONGER, catching_up};
use crate::test_db::{Companion, admin};

pub(crate) fn interaction() -> Interaction {
    Interaction {
        id: format!("i{}", Uuid::new_v4().simple()),
        token: "token".into(),
        command: "roll".into(),
        options: vec![],
        guild_id: Some("g1".into()),
        channel_id: Some("c1".into()),
        user_id: "u1".into(),
        manage_server: false,
        member_role_ids: vec![],
    }
}

fn roll() -> RequestBody {
    RequestBody::Roll(RollBody {
        expression: "1d20+5".into(),
        secret_to_gm: false,
    })
}

/// The companion as it runs: its listener up, quick timeouts for tests.
pub(crate) struct Running {
    companion: Companion,
    pub(crate) relay: Arc<Relay<FakeGateway>>,
    stop: watch::Sender<bool>,
    listener: tokio::task::JoinHandle<()>,
}

impl Running {
    pub(crate) async fn start(cfg: RelayConfig) -> Self {
        let companion = Companion::new().await;
        let wakes = Wakes::default();
        let (stop, stop_rx) = watch::channel(false);
        let listener = tokio::spawn(run_listener(
            companion.options.clone(),
            wakes.clone(),
            stop_rx,
        ));
        let relay = Arc::new(Relay::new(
            Arc::new(FakeGateway::new()),
            companion.db.clone(),
            wakes,
            cfg,
        ));
        Self {
            companion,
            relay,
            stop,
            listener,
        }
    }

    pub(crate) async fn stop(self) {
        let _ = self.stop.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(5), self.listener).await;
        drop(self.relay);
        self.companion.drop_role().await;
    }
}

/// The server, played by the test: decide the request for `interaction`
/// once it is written, and wake the companion. The request's id.
pub(crate) async fn decide(admin: &PgPool, interaction_id: &str, outcome: &Outcome) -> Uuid {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let decided: Option<Uuid> = sqlx::query_scalar(
            "UPDATE discord_requests SET state = $2, outcome = $3, decided_at = now()
             WHERE interaction_id = $1 AND state = 'pending'
             RETURNING id",
        )
        .bind(interaction_id)
        .bind(outcome.state().as_str())
        .bind(outcome.to_json())
        .fetch_optional(admin)
        .await
        .unwrap();
        if let Some(id) = decided {
            sqlx::query("SELECT pg_notify($1, $2)")
                .bind(channels::OUTCOMES)
                .bind(id.to_string())
                .execute(admin)
                .await
                .unwrap();
            return id;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the companion never asked"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn requests_for(admin: &PgPool, interaction_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM discord_requests WHERE interaction_id = $1")
        .bind(interaction_id)
        .fetch_one(admin)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_retried_interaction_is_one_request_answered_once() {
    let admin = admin().await;
    let running = Running::start(RelayConfig {
        outcome_poll: Duration::from_secs(30),
        ..RelayConfig::default()
    })
    .await;
    let asked = interaction();

    // Discord delivers it twice, at once.
    let first = {
        let relay = running.relay.clone();
        let asked = asked.clone();
        tokio::spawn(async move { relay.relay(&asked, roll()).await })
    };
    let second = {
        let relay = running.relay.clone();
        let asked = asked.clone();
        tokio::spawn(async move { relay.relay(&asked, roll()).await })
    };
    let outcome = Outcome::done("Mira rolled 1d20+5: 17", false);
    decide(&admin, &asked.id, &outcome).await;
    let mut results = vec![first.await.unwrap(), second.await.unwrap()];
    results.sort_by_key(|r| matches!(r, Relayed::Retry));

    assert_eq!(
        results,
        [Relayed::Answered(outcome.clone()), Relayed::Retry]
    );
    assert_eq!(
        requests_for(&admin, &asked.id).await,
        1,
        "one request for one interaction"
    );
    // And again later, after it was decided: still one, nothing more said.
    assert_eq!(running.relay.relay(&asked, roll()).await, Relayed::Retry);
    assert_eq!(requests_for(&admin, &asked.id).await, 1);

    let fake = running.relay.gateway();
    let acknowledged = fake
        .sent()
        .iter()
        .filter(|s| matches!(s, Sent::Acknowledged { interaction_id, .. } if *interaction_id == asked.id))
        .count();
    assert_eq!(acknowledged, 1, "acknowledged once");
    assert_eq!(
        fake.replies_to(&asked.id),
        [Reply {
            text: outcome.text.clone(),
            ephemeral: false
        }],
        "answered once, with the server's words, as public as it said"
    );
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_outcome_is_replied_to_once_and_a_silence_is_said() {
    let admin = admin().await;
    let running = Running::start(RelayConfig {
        // Long enough that only the wake can answer inside the test.
        outcome_poll: Duration::from_secs(30),
        outcome_timeout: Duration::from_secs(20),
        ..RelayConfig::default()
    })
    .await;

    let asked = interaction();
    let relaying = {
        let relay = running.relay.clone();
        let asked = asked.clone();
        tokio::spawn(async move { relay.relay(&asked, roll()).await })
    };
    let refused = Outcome::refused(RefusalReason::NotLinked);
    let id = decide(&admin, &asked.id, &refused).await;
    let started = tokio::time::Instant::now();
    assert_eq!(relaying.await.unwrap(), Relayed::Answered(refused.clone()));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "woken, not polled"
    );
    // The outcome's notification again, as after a reconnect: no second reply.
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(channels::OUTCOMES)
        .bind(id.to_string())
        .execute(&admin)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        running.relay.gateway().replies_to(&asked.id),
        [Reply {
            text: RefusalReason::NotLinked.text().into(),
            ephemeral: true
        }]
    );
    running.stop().await;

    // No server: the person is told, once, that it did not answer.
    let quiet = Running::start(RelayConfig {
        outcome_poll: Duration::from_millis(100),
        outcome_timeout: Duration::from_millis(500),
        ..RelayConfig::default()
    })
    .await;
    let unanswered = interaction();
    assert_eq!(
        quiet.relay.relay(&unanswered, roll()).await,
        Relayed::NoAnswer
    );
    assert_eq!(
        quiet.relay.gateway().replies_to(&unanswered.id),
        [Reply {
            text: NO_ANSWER.into(),
            ephemeral: true
        }]
    );
    sqlx::query("DELETE FROM discord_requests WHERE interaction_id = $1")
        .bind(&unanswered.id)
        .execute(&admin)
        .await
        .unwrap();
    quiet.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unknown_command_is_answered_and_asks_nothing() {
    let admin = admin().await;
    let running = Running::start(RelayConfig::default()).await;
    let mut asked = interaction();
    asked.command = "summon".into();
    assert_eq!(
        running.relay.handle_interaction(asked.clone()).await,
        Relayed::Unknown
    );
    assert_eq!(requests_for(&admin, &asked.id).await, 0);
    assert_eq!(running.relay.gateway().replies_to(&asked.id).len(), 1);
    running.stop().await;
}

/// A world registered on `channel`, made by the test as the server would.
pub(crate) async fn registered_world(admin: &PgPool, channel: &str) -> Uuid {
    let user = Uuid::now_v7();
    let world = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, username, password_hash, email) VALUES ($1, $2, 'x', $3)")
        .bind(user)
        .bind(format!("discord_test_{}", user.simple()))
        .bind(format!("discord_test_{}@example.invalid", user.simple()))
        .execute(admin)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO worlds (id, name, created_at, updated_at, created_by, updated_by)
         VALUES ($1, 'Discord test world', now(), now(), $2, $2)",
    )
    .bind(world)
    .bind(user)
    .execute(admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO discord_registrations (world_id, guild_id, channel_id, registered_by)
         VALUES ($1, 'g1', $2, $3)",
    )
    .bind(world)
    .bind(channel)
    .bind(user)
    .execute(admin)
    .await
    .unwrap();
    world
}

pub(crate) async fn queue(admin: &PgPool, world: Uuid, text: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO discord_posts (world_id, happening_key, kind, text)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(world)
    .bind(format!("test:{}", Uuid::new_v4().simple()))
    .bind(PostKind::Notice.as_str())
    .bind(PostText::new(text).to_json())
    .fetch_one(admin)
    .await
    .unwrap()
}

/// The state row is one per instance: the tests that write it take turns.
pub(crate) static STATE_ROW: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restart_resumes_posts_from_the_cursor_without_repeats() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let channel = format!("c{}", Uuid::new_v4().simple());
    let world = registered_world(&admin, &channel).await;
    let unregistered = {
        let other = format!("c{}", Uuid::new_v4().simple());
        let w = registered_world(&admin, &other).await;
        sqlx::query("DELETE FROM discord_registrations WHERE world_id = $1")
            .bind(w)
            .execute(&admin)
            .await
            .unwrap();
        w
    };

    let before = Running::start(RelayConfig::default()).await;
    // The first run starts after what is already there, or where it was.
    before.relay.post_pending().await.unwrap();
    queue(&admin, world, "one").await;
    queue(&admin, unregistered, "nowhere to go").await;
    queue(&admin, world, "two").await;
    before.relay.post_pending().await.unwrap();
    assert_eq!(before.relay.gateway().posts_to(&channel), ["one", "two"]);
    before.stop().await;

    // A new companion, as after a restart: the same state row, a new process.
    let after = Running::start(RelayConfig {
        post_retry: Duration::from_millis(10),
        ..RelayConfig::default()
    })
    .await;
    after.relay.post_pending().await.unwrap();
    assert!(
        after.relay.gateway().posts_to(&channel).is_empty(),
        "nothing posted before the restart is posted again"
    );
    queue(&admin, world, "three").await;
    after.relay.post_pending().await.unwrap();
    after.relay.post_pending().await.unwrap();
    assert_eq!(after.relay.gateway().posts_to(&channel), ["three"]);

    // A post the channel refuses is dropped after its tries, not retried forever.
    after
        .relay
        .gateway()
        .fail_posts_to(&channel, "missing_permissions");
    queue(&admin, world, "four").await;
    after.relay.post_pending().await.unwrap();
    assert_eq!(after.relay.gateway().posts_to(&channel), ["three"]);
    after.relay.heartbeat().await.unwrap();
    let errors: serde_json::Value =
        sqlx::query_scalar("SELECT errors FROM discord_companion_state WHERE id = 1")
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(errors[&channel], json!("missing_permissions"));
    after.stop().await;
}

#[tokio::test]
async fn the_heartbeat_says_when_it_was_seen() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let companion = Companion::new().await;
    companion
        .db
        .heartbeat(
            Some("ThunderForge Test"),
            &json!([{"id": "g1", "name": "Guild"}]),
            &json!({}),
        )
        .await
        .unwrap();
    let recent: bool = sqlx::query_scalar(
        "SELECT last_seen_at > now() - interval '30 seconds' FROM discord_companion_state WHERE id = 1",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    assert!(recent);
    companion.drop_role().await;
}

/// US7 scenario 7: a slow server is said to be slow at `slow_after`, and the
/// answer follows when it comes, to the same person.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_answer_is_said_to_be_slow_then_given() {
    let admin = admin().await;
    let running = Running::start(RelayConfig {
        outcome_poll: Duration::from_millis(50),
        slow_after: Duration::from_millis(300),
        outcome_timeout: Duration::from_secs(20),
        ..RelayConfig::default()
    })
    .await;
    let asked = interaction();
    let relaying = {
        let relay = running.relay.clone();
        let asked = asked.clone();
        tokio::spawn(async move { relay.relay(&asked, roll()).await })
    };
    tokio::time::sleep(Duration::from_millis(800)).await;
    let outcome = Outcome::done("You rolled 1d20+5: [12] = 17", true);
    decide(&admin, &asked.id, &outcome).await;
    assert_eq!(relaying.await.unwrap(), Relayed::Answered(outcome.clone()));
    assert_eq!(
        running.relay.gateway().replies_to(&asked.id),
        [
            Reply {
                text: TAKING_LONGER.into(),
                ephemeral: true
            },
            Reply {
                text: outcome.text.clone(),
                ephemeral: true
            }
        ]
    );
    running.stop().await;
}

async fn queue_aged(admin: &PgPool, world: Uuid, text: &str, hours: f64) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO discord_posts (world_id, happening_key, kind, text, created_at)
         VALUES ($1, $2, $3, $4, now() - make_interval(secs => $5)) RETURNING id",
    )
    .bind(world)
    .bind(format!("test:{}", Uuid::new_v4().simple()))
    .bind(PostKind::Roll.as_str())
    .bind(PostText::new(text).to_json())
    .bind(hours * 3600.0)
    .fetch_one(admin)
    .await
    .unwrap()
}

/// US8 scenario 3, FR-061: back after a long outage, a channel is told it
/// is catching up, gets what it missed within the window in order and once,
/// and is told how many older happenings were skipped instead of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn back_after_an_outage_a_channel_catches_up_within_the_window() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let channel = format!("c{}", Uuid::new_v4().simple());
    let world = registered_world(&admin, &channel).await;

    let before = Running::start(RelayConfig::default()).await;
    before.relay.post_pending().await.unwrap();
    before.stop().await;

    // While it was away: two happenings 30 hours ago, two within the day.
    queue_aged(&admin, world, "long ago", 30.0).await;
    queue_aged(&admin, world, "longer ago", 26.0).await;
    queue_aged(&admin, world, "this morning", 5.0).await;
    queue_aged(&admin, world, "just now", 0.0).await;

    let after = Running::start(RelayConfig::default()).await;
    after.relay.post_pending().await.unwrap();
    after.relay.post_pending().await.unwrap();
    assert_eq!(
        after.relay.gateway().posts_to(&channel),
        [catching_up(2).as_str(), "this morning", "just now"]
    );

    // Running on, a new happening is posted plainly.
    queue_aged(&admin, world, "later", 0.0).await;
    after.relay.post_pending().await.unwrap();
    assert_eq!(
        after.relay.gateway().posts_to(&channel).last().unwrap(),
        "later"
    );
    after.stop().await;
}

// Spec 127 US8 (T068): the companion fails loudly and boundedly. These need
// no database: the relay's pool points where nothing listens, and nothing
// here waits on it.

mod bounded {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::sync::watch;
    use tokio::task::JoinSet;

    use super::interaction;
    use crate::db::{Db, Wakes, unreachable_options};
    use crate::fake::FakeGateway;
    use crate::gateway::{DiscordGateway as _, GatewayEvent, Reply};
    use crate::relay::{BUSY, Relay, RelayConfig, RelayEnd, UNKNOWN_COMMAND, run};

    fn offline(cfg: RelayConfig) -> Arc<Relay<FakeGateway>> {
        Arc::new(Relay::new(
            Arc::new(FakeGateway::new()),
            Db::unreachable(),
            Wakes::default(),
            cfg,
        ))
    }

    fn ready() -> GatewayEvent {
        GatewayEvent::Ready {
            application_name: None,
            guild_ids: vec![],
        }
    }

    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(tokio::time::Instant::now() < deadline, "never: {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn a_gateway_that_ends_is_gateway_closed() {
        let relay = offline(RelayConfig::default());
        let connected = relay.gateway_connected();
        assert!(!connected.load(Ordering::Acquire), "not before Ready");
        let (_stop, stop_rx) = watch::channel(false);
        let running = tokio::spawn(run(relay.clone(), unreachable_options(), stop_rx));

        relay.gateway().push(ready());
        until("connected", || connected.load(Ordering::Acquire)).await;
        // An interaction on the way still goes through the bound and is
        // answered.
        let mut asked = interaction();
        asked.command = "summon".into();
        relay
            .gateway()
            .push(GatewayEvent::Interaction(asked.clone()));
        relay.gateway().close();

        let end = tokio::time::timeout(Duration::from_secs(10), running)
            .await
            .expect("run ends when the gateway does")
            .unwrap();
        assert_eq!(end, RelayEnd::GatewayClosed);
        assert!(
            !connected.load(Ordering::Acquire),
            "closed is not connected"
        );
        until("the interaction answered", || {
            !relay.gateway().replies_to(&asked.id).is_empty()
        })
        .await;
        assert_eq!(
            relay.gateway().replies_to(&asked.id),
            [Reply {
                text: UNKNOWN_COMMAND.into(),
                ephemeral: true
            }]
        );
    }

    #[tokio::test]
    async fn a_stop_is_stopped() {
        let relay = offline(RelayConfig::default());
        let connected = relay.gateway_connected();
        let (stop, stop_rx) = watch::channel(false);
        let running = tokio::spawn(run(relay.clone(), unreachable_options(), stop_rx));
        relay.gateway().push(ready());
        until("connected", || connected.load(Ordering::Acquire)).await;

        stop.send(true).unwrap();
        let end = tokio::time::timeout(Duration::from_secs(10), running)
            .await
            .expect("run ends when told to stop")
            .unwrap();
        assert_eq!(end, RelayEnd::Stopped);
        assert!(!connected.load(Ordering::Acquire));
    }

    /// 100 interactions at once, each holding its slot for `hold`. How many
    /// ran, the most that ran at once, and each interaction's replies.
    async fn hundred_at_once(hold: Duration) -> (usize, usize, Vec<Vec<Reply>>) {
        let relay = offline(RelayConfig::default());
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let asked: Vec<_> = (0..100).map(|_| interaction()).collect();
        let mut tasks = JoinSet::new();
        for one in asked.clone() {
            let relay = relay.clone();
            let running = running.clone();
            let most = most.clone();
            tasks.spawn(async move {
                let worker = relay.clone();
                relay
                    .bounded(one, move |one| async move {
                        let now = running.fetch_add(1, Ordering::AcqRel) + 1;
                        most.fetch_max(now, Ordering::AcqRel);
                        tokio::time::sleep(hold).await;
                        running.fetch_sub(1, Ordering::AcqRel);
                        worker
                            .gateway()
                            .reply(
                                &one,
                                &Reply {
                                    text: "done".into(),
                                    ephemeral: true,
                                },
                            )
                            .await
                            .unwrap();
                    })
                    .await
            });
        }
        let ran = tasks
            .join_all()
            .await
            .into_iter()
            .filter(Option::is_some)
            .count();
        let replies = asked
            .iter()
            .map(|one| relay.gateway().replies_to(&one.id))
            .collect();
        (ran, most.load(Ordering::Acquire), replies)
    }

    fn told_busy(replies: &[Vec<Reply>]) -> usize {
        replies
            .iter()
            .filter(|r| r.iter().any(|r| r.text == BUSY))
            .count()
    }

    #[tokio::test(start_paused = true)]
    async fn at_most_32_run_at_once_and_one_waiting_past_2s_is_told_busy() {
        let cfg = RelayConfig::default();
        assert_eq!(cfg.interaction_permits, 32);
        assert_eq!(cfg.permit_wait, Duration::from_secs(2));

        // Every slot held past the wait: 32 run, the other 68 are told.
        let started = tokio::time::Instant::now();
        let (ran, most, replies) = hundred_at_once(Duration::from_secs(5)).await;
        assert_eq!(most, 32, "at most 32 at once");
        assert_eq!(ran, 32);
        assert_eq!(told_busy(&replies), 68);
        assert!(
            replies.iter().all(|r| r.len() == 1),
            "every interaction answered exactly once, none dropped"
        );
        assert!(started.elapsed() < Duration::from_secs(6));

        // Slots freed within the wait are taken: the second 32 run after
        // waiting 1.5 s; the rest would wait 3 s and are told.
        let (ran, most, replies) = hundred_at_once(Duration::from_millis(1500)).await;
        assert_eq!(most, 32);
        assert_eq!(ran, 64);
        assert_eq!(told_busy(&replies), 36);
        assert!(replies.iter().all(|r| r.len() == 1));
    }
}
