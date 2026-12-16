//! Spec 051 T041: requests to pause, and the decision on one, through the
//! module.

// `test_lock` is held across the awaits on purpose: it serialises these tests
// against `migration_tests`.
#![allow(clippy::await_holding_lock)]

use std::sync::Arc;

use sqlx::PgConnection;
use uuid::Uuid;

use super::models::{PauseRequest, PauseRequestState, PauseTrigger, PauseTriggerKind, PlayPause};
use super::requests::{
    Decision, RaiseOutcome, TakedownReach, decide_pg as decide, raise_for_takedown,
    raise_pg as raise, triggers_of_request_pg as triggers_of_request,
};
use super::{PauseError, TriggerDetail, pause_world_pg as pause_world};
use crate::graphql::queries::play_pause::world_play_state_of;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;
use crate::world_events::EVENT_CODE_WORLD_PLAY_PAUSED;

fn takedown(action: Uuid) -> TriggerDetail {
    TriggerDetail {
        kind: PauseTriggerKind::Takedown,
        moderation_action_id: Some(action),
        entity_type: Some("scene".into()),
        entity_id: Some(Uuid::now_v7()),
        note: None,
    }
}

fn reach(world: Uuid, action: Uuid) -> TakedownReach {
    TakedownReach {
        world_id: world,
        moderation_action_id: action,
        entity_type: "world_actor".into(),
        entity_id: Uuid::now_v7(),
    }
}

/// A beat just now, written as the heartbeat would.
async fn played(conn: &mut PgConnection, world: Uuid) {
    sqlx::query!(
        "INSERT INTO world_live_play (world_id, last_beat_at) VALUES ($1, now())",
        world
    )
    .execute(conn)
    .await
    .unwrap();
}

async fn requests_of(conn: &mut PgConnection, world: Uuid) -> Vec<PauseRequest> {
    sqlx::query_as!(
        PauseRequest,
        r#"SELECT id, world_id, world_name, raised_at, state AS "state: PauseRequestState",
                  decided_by, decided_by_name, decided_at, decision_note,
                  created_by, updated_by, updated_at
           FROM world_play_pause_requests WHERE world_id = $1"#,
        world
    )
    .fetch_all(conn)
    .await
    .unwrap()
}

async fn pauses_of(conn: &mut PgConnection, world: Uuid) -> Vec<PlayPause> {
    sqlx::query_as!(
        PlayPause,
        "SELECT id, world_id, world_name, paused_by, paused_by_name, paused_at, grounds,
                request_id, lifted_by, lifted_by_name, lifted_at, lift_grounds,
                created_by, updated_by, updated_at
         FROM world_play_pauses WHERE world_id = $1",
        world
    )
    .fetch_all(conn)
    .await
    .unwrap()
}

async fn pause_triggers(conn: &mut PgConnection, pause: Uuid) -> Vec<PauseTrigger> {
    sqlx::query_as!(
        PauseTrigger,
        r#"SELECT id, request_id, pause_id, kind AS "kind: PauseTriggerKind",
                  moderation_action_id, entity_type, entity_id, note, recorded_at, created_by
           FROM world_play_pause_triggers WHERE pause_id = $1 ORDER BY id"#,
        pause
    )
    .fetch_all(conn)
    .await
    .unwrap()
}

async fn pause_events(conn: &mut PgConnection, world: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM world_events WHERE world_id = $1 AND event_code = $2"#,
        world,
        EVENT_CODE_WORLD_PLAY_PAUSED,
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

fn requested(outcome: RaiseOutcome) -> Uuid {
    match outcome {
        RaiseOutcome::Requested { request_id } => request_id,
        other => panic!("a request was expected: {other:?}"),
    }
}

/// A raise makes one pending request, raised by nobody, carrying its trigger.
/// It pauses nothing (FR-032).
#[tokio::test]
async fn a_raise_creates_one_pending_request_with_its_trigger() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    // Rolled back on drop, as `test_transaction` was.
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    {
        let owner = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, owner);
        let action = Uuid::now_v7();

        let request_id = requested(raise(conn, world, &takedown(action)).await.unwrap());

        let [request] = requests_of(conn, world).await.try_into().unwrap();
        assert_eq!(request.id, request_id);
        assert_eq!(request.state, PauseRequestState::Pending);
        assert!(request.world_name.starts_with("Test World"));
        assert_eq!((request.created_by, request.decided_by), (None, None));

        let [trigger] = triggers_of_request(conn, request_id)
            .await
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(trigger.kind, PauseTriggerKind::Takedown);
        assert_eq!(trigger.moderation_action_id, Some(action));
        assert_eq!(trigger.pause_id, None);

        assert!(
            pauses_of(conn, world).await.is_empty(),
            "a request pauses nothing"
        );
        assert_eq!(pause_events(conn, world).await, 0);
    }
}

/// FR-033: a second trigger for a world with a pending request joins it, and
/// the same moderation action raised again records once.
#[tokio::test]
async fn a_second_raise_joins_the_pending_request_and_a_repeat_records_once() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    // Rolled back on drop, as `test_transaction` was.
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    {
        let owner = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, owner);
        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());

        let request_id = requested(raise(conn, world, &takedown(first)).await.unwrap());
        assert_eq!(
            requested(raise(conn, world, &takedown(second)).await.unwrap()),
            request_id
        );
        assert_eq!(
            requested(raise(conn, world, &takedown(first)).await.unwrap()),
            request_id,
            "a retried hook lands on the same request"
        );

        assert_eq!(
            requests_of(conn, world).await.len(),
            1,
            "one request per world"
        );
        let actions: Vec<_> = triggers_of_request(conn, request_id)
            .await
            .unwrap()
            .into_iter()
            .map(|t| t.moderation_action_id)
            .collect();
        assert_eq!(actions, vec![Some(first), Some(second)], "each action once");
    }
}

/// FR-036: a trigger for a paused world is added to the pause, and no request
/// is made.
#[tokio::test]
async fn a_raise_for_a_paused_world_joins_the_pause_and_makes_no_request() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    // Rolled back on drop, as `test_transaction` was.
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    {
        let operator = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, operator);
        let pause = pause_world(conn, operator, world, "Grounds.", TriggerDetail::operator())
            .await
            .unwrap()
            .pause;
        let action = Uuid::now_v7();

        assert_eq!(
            raise(conn, world, &takedown(action)).await.unwrap(),
            RaiseOutcome::AddedToPause { pause_id: pause.id }
        );
        raise(conn, world, &takedown(action)).await.unwrap();

        assert!(requests_of(conn, world).await.is_empty(), "no request");
        let triggers = pause_triggers(conn, pause.id).await;
        assert_eq!(triggers.len(), 2, "the operator's, and the takedown once");
        assert_eq!(triggers[1].moderation_action_id, Some(action));
        assert_eq!(pauses_of(conn, world).await.len(), 1, "no second pause");
        assert_eq!(pause_events(conn, world).await, 1, "no second event");
    }
}

/// US3 AS4: a takedown on a world nobody is playing raises nothing. A beat
/// two minutes old is nobody playing.
#[tokio::test]
async fn a_takedown_on_a_world_not_in_live_play_raises_nothing() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    // Rolled back on drop, as `test_transaction` was.
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    {
        let owner = insert_test_user(&mut db);
        let never = insert_test_world(&mut db, owner);
        let long_ago = insert_test_world(&mut db, owner);
        let live = insert_test_world(&mut db, owner);
        sqlx::query!(
            "INSERT INTO world_live_play (world_id, last_beat_at) VALUES ($1, $2)",
            long_ago,
            chrono::Utc::now().naive_utc() - chrono::Duration::minutes(2),
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        played(conn, live).await;

        for world in [never, long_ago] {
            assert_eq!(
                raise_for_takedown(conn, &reach(world, Uuid::now_v7()))
                    .await
                    .unwrap(),
                RaiseOutcome::NotLive
            );
            assert!(requests_of(conn, world).await.is_empty());
        }
        requested(
            raise_for_takedown(conn, &reach(live, Uuid::now_v7()))
                .await
                .unwrap(),
        );
        assert_eq!(requests_of(conn, live).await.len(), 1);
    }
}

/// FR-034: approving pauses the world on the note, naming the request, with
/// event 28. The request's triggers stay on the request, and another world's
/// request is untouched.
#[tokio::test]
async fn approving_pauses_with_the_request_named_and_moves_nothing_else() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    // Rolled back on drop, as `test_transaction` was.
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    {
        let operator = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, operator);
        let other = insert_test_world(&mut db, operator);
        let request_id = requested(raise(conn, world, &takedown(Uuid::now_v7())).await.unwrap());
        let other_request = requested(raise(conn, other, &takedown(Uuid::now_v7())).await.unwrap());

        assert!(matches!(
            decide(conn, operator, request_id, Decision::Approve, "  ").await,
            Err(PauseError::GroundsRequired)
        ));
        assert!(matches!(
            decide(conn, operator, Uuid::now_v7(), Decision::Approve, "Note.").await,
            Err(PauseError::RequestNotFound)
        ));

        let outcome = decide(
            conn,
            operator,
            request_id,
            Decision::Approve,
            " The scene is on the table. ",
        )
        .await
        .unwrap();
        assert!(outcome.decided_here);
        assert_eq!(outcome.request.state, PauseRequestState::Approved);
        assert_eq!(outcome.request.decided_by, Some(operator));
        assert_eq!(
            outcome.request.decision_note.as_deref(),
            Some("The scene is on the table.")
        );

        let pause = outcome.pause.expect("approval pauses");
        assert!(pause.is_active());
        assert_eq!(pause.request_id, Some(request_id));
        assert_eq!(pause.grounds, "The scene is on the table.");
        assert_eq!(pauses_of(conn, world).await.len(), 1);
        assert_eq!(
            pause_events(conn, world).await,
            1,
            "event 28, as a direct pause"
        );
        assert!(
            pause_triggers(conn, pause.id).await.is_empty(),
            "the triggers stay on the request, reached through request_id"
        );
        assert_eq!(
            triggers_of_request(conn, request_id).await.unwrap().len(),
            1
        );

        let [untouched] = requests_of(conn, other).await.try_into().unwrap();
        assert_eq!(untouched.id, other_request);
        assert_eq!(untouched.state, PauseRequestState::Pending);
        assert!(pauses_of(conn, other).await.is_empty());
    }
}

/// FR-034: declining records the decision on the request, and nothing a
/// member can reach: no event, no pause, no history.
#[tokio::test]
async fn declining_records_no_event_and_nothing_a_member_sees() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    // Rolled back on drop, as `test_transaction` was.
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    {
        let operator = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, operator);
        let request_id = requested(raise(conn, world, &takedown(Uuid::now_v7())).await.unwrap());

        let outcome = decide(conn, operator, request_id, Decision::Decline, "Not live.")
            .await
            .unwrap();
        assert!(outcome.decided_here);
        assert_eq!(outcome.request.state, PauseRequestState::Declined);
        assert!(outcome.pause.is_none());

        assert_eq!(pause_events(conn, world).await, 0);
        assert!(pauses_of(conn, world).await.is_empty());
        let seen = world_play_state_of(conn, world).await.unwrap();
        assert!(!seen.paused && seen.history.is_empty());

        // A later raise opens a fresh request: the declined one is final.
        let again = requested(raise(conn, world, &takedown(Uuid::now_v7())).await.unwrap());
        assert_ne!(again, request_id);
    }
}

/// FR-036 on approval: a world paused while its request waited takes the
/// request's triggers, and the approver's note, onto the pause that exists.
#[tokio::test]
async fn approving_a_request_for_a_paused_world_adds_to_that_pause() {
    let _lock = super::test_lock();
    let state = test_app_state();
    let mut db = test_db();
    // Rolled back on drop, as `test_transaction` was.
    let mut tx = state.pg.begin().await.unwrap();
    let conn = &mut *tx;
    {
        let operator = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, operator);
        let action = Uuid::now_v7();
        let request_id = requested(raise(conn, world, &takedown(action)).await.unwrap());
        let pause = pause_world(conn, operator, world, "Direct.", TriggerDetail::operator())
            .await
            .unwrap()
            .pause;

        let outcome = decide(conn, operator, request_id, Decision::Approve, "Agreed.")
            .await
            .unwrap();
        assert!(outcome.decided_here);
        assert_eq!(outcome.pause.map(|p| p.id), Some(pause.id));
        assert_eq!(pauses_of(conn, world).await.len(), 1, "no second pause");
        assert_eq!(pause_events(conn, world).await, 1, "no second event");

        let triggers = pause_triggers(conn, pause.id).await;
        let kinds: Vec<_> = triggers.iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            vec![
                PauseTriggerKind::Operator,
                PauseTriggerKind::Operator,
                PauseTriggerKind::Takedown
            ]
        );
        assert_eq!(triggers[1].note.as_deref(), Some("Agreed."));
        assert_eq!(triggers[2].moderation_action_id, Some(action));
    }
}

/// FR-035, on two connections at once: two operators approve one request
/// together. Exactly one pause results, and the operator who lost is told who
/// decided.
///
/// Committed rather than rolled back — two connections cannot share one test
/// transaction, and sharing one would test nothing. The rows are records the
/// schema forbids deleting, in a world of their own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_concurrent_decisions_make_one_pause_and_the_loser_is_told_who() {
    let _lock = super::test_lock();
    // Needs two decisions in flight at once, so it keeps a pool of its own size whatever
    // THUNDERFORGE_TEST_POOL_MAX says (spec 109 T043).
    let mut state = test_app_state();
    state.pg = crate::test_support::test_pool_of(4);
    let mut db = test_db();
    let first = insert_test_user(&mut db);
    let second = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, first);
    let request_id = {
        let mut conn = state.pg.acquire().await.unwrap();
        requested(
            raise(&mut conn, world, &takedown(Uuid::now_v7()))
                .await
                .unwrap(),
        )
    };

    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let mut deciders = Vec::new();
    for operator in [first, second] {
        let mut conn = state.pg.acquire().await.unwrap();
        let barrier = Arc::clone(&barrier);
        deciders.push(tokio::spawn(async move {
            barrier.wait().await;
            decide(
                &mut conn,
                operator,
                request_id,
                Decision::Approve,
                "Both of us saw it.",
            )
            .await
            .map(|outcome| (operator, outcome))
        }));
    }
    let mut outcomes = Vec::new();
    for decider in deciders {
        outcomes.push(decider.await.unwrap().expect("neither decision errors"));
    }

    let winners: Vec<_> = outcomes.iter().filter(|(_, o)| o.decided_here).collect();
    let losers: Vec<_> = outcomes.iter().filter(|(_, o)| !o.decided_here).collect();
    assert_eq!((winners.len(), losers.len()), (1, 1), "one decision wins");
    let (winner, won) = winners[0];
    let (_, lost) = losers[0];

    assert_eq!(lost.request.decided_by, Some(*winner));
    assert_eq!(lost.request.decided_by_name, won.request.decided_by_name);
    assert_eq!(lost.request.decided_at, won.request.decided_at);
    assert_eq!(
        lost.pause.as_ref().map(|p| p.id),
        won.pause.as_ref().map(|p| p.id),
        "the loser is shown the winner's pause"
    );

    let mut conn = state.pg.acquire().await.unwrap();
    assert_eq!(
        pauses_of(&mut conn, world).await.len(),
        1,
        "exactly one pause"
    );
    assert_eq!(pause_events(&mut conn, world).await, 1);
}
