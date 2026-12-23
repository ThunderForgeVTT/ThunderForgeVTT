//! Spec 123 T008: the adjudication loop decides each request once, refuses
//! everything while the flag is off, and tells the companion.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use sqlx::postgres::PgListener;
use thunderforge_discord_protocol::{Outcome, RefusalReason, channels};
use tokio::sync::{Notify, watch};
use uuid::Uuid;

use super::requests::{AdjudicatorConfig, Request, decide_one, record, release_interrupted, run};
use crate::test_support::{own_connection, test_app_state};

/// A pending request as the companion writes it.
async fn ask(kind: &str, body: serde_json::Value) -> Uuid {
    ask_as(Uuid::now_v7(), kind, body).await
}

async fn ask_as(id: Uuid, kind: &str, body: serde_json::Value) -> Uuid {
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
         VALUES ($1, $2, $3, '1', '2', '3', $4)",
        id,
        format!("test-{}", Uuid::new_v4().simple()),
        kind,
        body,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    id
}

async fn decided(id: Uuid) -> (String, Option<Outcome>) {
    let mut conn = own_connection().await.unwrap();
    let row = sqlx::query!(
        "SELECT state, outcome FROM discord_requests WHERE id = $1",
        id
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (
        row.state,
        row.outcome.map(|o| serde_json::from_value(o).unwrap()),
    )
}

fn reason(outcome: &Option<Outcome>) -> Option<RefusalReason> {
    outcome.as_ref().and_then(|o| o.reason)
}

#[tokio::test]
async fn every_request_is_refused_while_the_flag_is_off_and_the_companion_is_told() {
    let state = test_app_state();
    let mut listener = PgListener::connect_with(&state.pg).await.unwrap();
    listener.listen(channels::OUTCOMES).await.unwrap();

    let id = ask("roll", json!({"expression": "1d20"})).await;
    assert_eq!(
        decide_one(&state, Some(false), Some(id)).await.unwrap(),
        Some(id)
    );

    let (row_state, outcome) = decided(id).await;
    assert_eq!(row_state, "refused");
    assert_eq!(reason(&outcome), Some(RefusalReason::FeatureOff));
    assert!(outcome.unwrap().ephemeral);

    let heard = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if listener.recv().await.unwrap().payload() == id.to_string() {
                break;
            }
        }
    })
    .await;
    assert!(
        heard.is_ok(),
        "discord_outcomes carries the decided request's id"
    );
}

#[tokio::test]
async fn unknown_and_malformed_kinds_are_refused() {
    let state = test_app_state();
    for (kind, body, expected) in [
        ("summon_dragon", json!({}), RefusalReason::UnknownKind),
        (
            "roll",
            json!({"no_expression": true}),
            RefusalReason::Invalid,
        ),
        // Every kind this build names now has its handler (US4, US5 and US7
        // joined), so no kind is left to be refused as not yet available.
    ] {
        let id = ask(kind, body).await;
        assert_eq!(
            decide_one(&state, Some(true), Some(id)).await.unwrap(),
            Some(id)
        );
        let (row_state, outcome) = decided(id).await;
        assert_eq!(
            (row_state.as_str(), reason(&outcome)),
            ("refused", Some(expected)),
            "{kind}"
        );
    }
}

#[tokio::test]
async fn a_request_is_decided_once_however_many_servers_try() {
    let state = test_app_state();
    let id = ask("register", json!({"world": "The Crypt"})).await;

    let tries: Vec<_> = (0..4)
        .map(|_| {
            let state = state.clone();
            tokio::spawn(async move { decide_one(&state, Some(false), Some(id)).await.unwrap() })
        })
        .collect();
    let mut won = 0;
    for t in tries {
        if t.await.unwrap() == Some(id) {
            won += 1;
        }
    }
    assert_eq!(won, 1, "exactly one server decides it");
    assert_eq!(
        decide_one(&state, Some(false), Some(id)).await.unwrap(),
        None
    );

    // A decision written after another is not written.
    let mut conn = own_connection().await.unwrap();
    assert!(
        !record(&mut conn, id, &Outcome::done("again", false))
            .await
            .unwrap(),
        "an outcome is written only over `deciding`"
    );
    assert_eq!(
        reason(&decided(id).await.1),
        Some(RefusalReason::FeatureOff)
    );
}

#[tokio::test]
async fn a_decision_cut_short_is_refused_as_interrupted_not_decided_again() {
    let id = ask("roll", json!({"expression": "d6"})).await;
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "UPDATE discord_requests SET state = 'deciding', claimed_at = now() - interval '10 minutes'
         WHERE id = $1",
        id
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    let fresh = ask("roll", json!({"expression": "d6"})).await;
    sqlx::query!(
        "UPDATE discord_requests SET state = 'deciding', claimed_at = now() WHERE id = $1",
        fresh
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    for only in [id, fresh] {
        release_interrupted(&mut conn, Duration::from_secs(120), Some(only))
            .await
            .unwrap();
    }
    let (row_state, outcome) = decided(id).await;
    assert_eq!(
        (row_state.as_str(), reason(&outcome)),
        ("refused", Some(RefusalReason::Interrupted))
    );
    assert_eq!(
        decided(fresh).await.0,
        "deciding",
        "one still being decided is left alone"
    );
}

/// The loop decides on a wake, well before its poll would, and on its poll
/// with no wake at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_loop_decides_when_woken_and_on_its_poll() {
    let state = test_app_state();

    for (poll, woken) in [
        (Duration::from_secs(30), true),
        (Duration::from_millis(200), false),
    ] {
        let id = Uuid::now_v7();
        let wake = Arc::new(Notify::new());
        let (stop, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run(
            state.clone(),
            wake.clone(),
            AdjudicatorConfig {
                poll,
                only: Some(id),
                ..AdjudicatorConfig::default()
            },
            stop_rx,
            &no_beat,
        ));
        // Let the loop's first pass go by before asking it.
        tokio::time::sleep(Duration::from_millis(300)).await;
        ask_as(id, "roll", json!({"expression": "1d20"})).await;
        let started = Instant::now();
        if woken {
            wake.notify_one();
        }
        loop {
            if decided(id).await.0 != "pending" {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "never decided (woken: {woken})"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let _ = stop.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
    }
}

#[test]
fn a_request_reads_its_body_by_kind() {
    let request = Request {
        id: Uuid::nil(),
        interaction_id: "i".into(),
        kind: "check".into(),
        discord_user_id: "1".into(),
        guild_id: Some("2".into()),
        channel_id: None,
        body: json!({"name": "Stealth", "advantage": "disadvantage"}),
    };
    assert!(request.body().is_ok());
}

/// The adjudicator's heartbeat, unused here (spec 127 US6).
fn no_beat() {}
