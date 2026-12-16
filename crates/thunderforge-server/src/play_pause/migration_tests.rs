//! Spec 051 T006: what the migration promises, asked of the database directly.
//!
//! Every rule here is also kept by [`super::pause_world`] and
//! [`super::lift_pause`]. These tests go around them on purpose, in raw SQL:
//! the claim is that the record holds against a route that never calls this
//! module, and a test through the module would prove only the module.
//!
//! Each test runs inside a transaction it rolls back, so the rows written to
//! prove a record cannot be deleted do not stay behind as rows that cannot be
//! deleted. A refusal aborts the statement, so each attempt runs in its own
//! savepoint ([`refused`]) and the transaction carries on.

//!
//! Spec 109: through sqlx, with every value bound rather than written into
//! the SQL. Each test runs on a connection of its own (`db_sync`), as
//! `settings_migration_tests` does, so `test_lock` is never held across an
//! await.

use sqlx::postgres::{PgArguments, Postgres};
use sqlx::query::Query;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::test_support::db_sync;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};

const UP: &str = include_str!("../../migrations/202609131700000000_pausing_a_worlds_play.up.sql");
const DOWN: &str =
    include_str!("../../migrations/202609131700000000_pausing_a_worlds_play.down.sql");

type Statement<'q> = Query<'q, Postgres, PgArguments>;

/// Whether the database refused `statement`. The attempt is rolled back to a
/// savepoint either way, so a refusal does not poison the test's transaction
/// and an unexpected success does not leak into the next assertion.
async fn refused(conn: &mut PgConnection, statement: Statement<'_>) -> bool {
    let mut savepoint = conn.begin().await.expect("a savepoint");
    let outcome = statement.execute(&mut *savepoint).await;
    // Undo a success too: the question is only whether it was allowed.
    savepoint.rollback().await.expect("roll back the savepoint");
    outcome.is_err()
}

async fn allowed(conn: &mut PgConnection, statement: Statement<'_>) -> bool {
    !refused(conn, statement).await
}

fn pause_sql<'q>(id: Uuid, world: Uuid, operator: Uuid, grounds: &'q str) -> Statement<'q> {
    sqlx::query!(
        "INSERT INTO world_play_pauses
           (id, world_id, world_name, paused_by, paused_by_name, grounds, created_by, updated_by)
         VALUES ($1, $2, 'A World', $3, 'operator', $4, $3, $3)",
        id,
        world,
        operator,
        grounds,
    )
}

fn request_sql(id: Uuid, world: Uuid) -> Statement<'static> {
    sqlx::query!(
        "INSERT INTO world_play_pause_requests (id, world_id, world_name)
         VALUES ($1, $2, 'A World')",
        id,
        world,
    )
}

fn lift_sql(id: Uuid, operator: Uuid) -> Statement<'static> {
    sqlx::query!(
        "UPDATE world_play_pauses SET lifted_by = $2, lifted_by_name = 'operator',
           lifted_at = now(), lift_grounds = 'resolved' WHERE id = $1",
        id,
        operator,
    )
}

#[derive(Clone, Copy)]
struct Fixture {
    operator: Uuid,
    world: Uuid,
}

/// Committed on a connection of its own; what the test writes is not.
fn fixture() -> Fixture {
    let mut db = test_db();
    let operator = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, operator);
    Fixture { operator, world }
}

/// Run `body` inside a transaction that is rolled back, holding `test_lock`.
fn in_rolled_back_transaction<F>(body: F)
where
    F: for<'c> FnOnce(
            &'c mut PgConnection,
        )
            -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'c>>
        + Send
        + 'static,
{
    let _lock = super::test_lock();
    db_sync(move |conn| {
        Box::pin(async move {
            let mut tx = conn.begin().await.expect("a transaction");
            body(&mut tx).await;
            tx.rollback().await.expect("roll back");
        })
    });
}

/// One active pause per world, and pausing again after a lift is a new row.
#[test]
fn a_second_active_pause_for_a_world_is_refused() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            let first = Uuid::now_v7();
            pause_sql(first, f.world, f.operator, "abuse")
                .execute(&mut *conn)
                .await
                .unwrap();

            assert!(
                refused(
                    conn,
                    pause_sql(Uuid::now_v7(), f.world, f.operator, "again")
                )
                .await,
                "two active pauses for one world"
            );

            lift_sql(first, f.operator)
                .execute(&mut *conn)
                .await
                .unwrap();
            assert!(
                allowed(
                    conn,
                    pause_sql(Uuid::now_v7(), f.world, f.operator, "again")
                )
                .await,
                "a lifted pause does not stop the world being paused again"
            );
        })
    });
}

/// FR-033.
#[test]
fn a_second_pending_request_for_a_world_is_refused() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            request_sql(Uuid::now_v7(), f.world)
                .execute(&mut *conn)
                .await
                .unwrap();
            assert!(refused(conn, request_sql(Uuid::now_v7(), f.world)).await);
        })
    });
}

/// FR-004, including grounds that are only whitespace.
#[test]
fn blank_grounds_are_refused() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            assert!(refused(conn, pause_sql(Uuid::now_v7(), f.world, f.operator, "")).await);
            assert!(refused(conn, pause_sql(Uuid::now_v7(), f.world, f.operator, "   ")).await);

            let pause = Uuid::now_v7();
            pause_sql(pause, f.world, f.operator, "abuse")
                .execute(&mut *conn)
                .await
                .unwrap();
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pauses SET lifted_by = $2, lifted_by_name = 'operator',
                           lifted_at = now(), lift_grounds = '  ' WHERE id = $1",
                        pause,
                        f.operator,
                    )
                )
                .await,
                "a lift on blank grounds"
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pauses SET lifted_at = now() WHERE id = $1",
                        pause
                    )
                )
                .await,
                "a lift that names nobody"
            );
        })
    });
}

/// A lift happens once, changes only the lift, and cannot be undone.
#[test]
fn a_lifted_pause_cannot_be_relifted_or_unlifted() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            let pause = Uuid::now_v7();
            pause_sql(pause, f.world, f.operator, "abuse")
                .execute(&mut *conn)
                .await
                .unwrap();

            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pauses SET grounds = 'rewritten' WHERE id = $1",
                        pause
                    )
                )
                .await,
                "an active pause's grounds are not editable"
            );

            lift_sql(pause, f.operator)
                .execute(&mut *conn)
                .await
                .unwrap();

            assert!(
                refused(conn, lift_sql(pause, f.operator)).await,
                "a second lift"
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pauses SET lifted_by = NULL, lifted_by_name = NULL,
                           lifted_at = NULL, lift_grounds = NULL WHERE id = $1",
                        pause
                    )
                )
                .await,
                "un-lifting"
            );
        })
    });
}

/// FR-035: a decision is final.
#[test]
fn a_decided_request_cannot_change() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            let request = Uuid::now_v7();
            request_sql(request, f.world)
                .execute(&mut *conn)
                .await
                .unwrap();

            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pause_requests SET state = 'Declined' WHERE id = $1",
                        request
                    )
                )
                .await,
                "a decision with no decider, time or note"
            );

            sqlx::query!(
                "UPDATE world_play_pause_requests SET state = 'Declined', decided_by = $2,
                   decided_by_name = 'operator', decided_at = now(), decision_note = 'not needed'
                 WHERE id = $1",
                request,
                f.operator,
            )
            .execute(&mut *conn)
            .await
            .unwrap();

            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pause_requests SET state = 'Approved',
                           decision_note = 'changed my mind' WHERE id = $1",
                        request
                    )
                )
                .await
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pause_requests SET decision_note = 'reworded'
                         WHERE id = $1",
                        request
                    )
                )
                .await
            );
        })
    });
}

/// FR-053: the record is never deleted, whichever of the three tables.
#[test]
fn deleting_from_any_record_table_is_refused() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            let pause = Uuid::now_v7();
            let request = Uuid::now_v7();
            pause_sql(pause, f.world, f.operator, "abuse")
                .execute(&mut *conn)
                .await
                .unwrap();
            request_sql(request, f.world)
                .execute(&mut *conn)
                .await
                .unwrap();
            sqlx::query!(
                "INSERT INTO world_play_pause_triggers (id, pause_id, kind)
                 VALUES ($1, $2, 'Operator')",
                Uuid::now_v7(),
                pause,
            )
            .execute(&mut *conn)
            .await
            .unwrap();

            assert!(
                refused(
                    conn,
                    sqlx::query!("DELETE FROM world_play_pauses WHERE id = $1", pause)
                )
                .await
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "DELETE FROM world_play_pause_requests WHERE id = $1",
                        request
                    )
                )
                .await
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "DELETE FROM world_play_pause_triggers WHERE pause_id = $1",
                        pause
                    )
                )
                .await
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "UPDATE world_play_pause_triggers SET note = 'rewritten'
                         WHERE pause_id = $1",
                        pause
                    )
                )
                .await,
                "a trigger is not edited either"
            );
        })
    });
}

/// A trigger belongs to exactly one of a request and a pause, and a takedown
/// names its action.
#[test]
fn a_trigger_with_both_or_neither_owner_is_refused() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            let pause = Uuid::now_v7();
            let request = Uuid::now_v7();
            pause_sql(pause, f.world, f.operator, "abuse")
                .execute(&mut *conn)
                .await
                .unwrap();
            request_sql(request, f.world)
                .execute(&mut *conn)
                .await
                .unwrap();

            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "INSERT INTO world_play_pause_triggers (id, request_id, pause_id, kind)
                         VALUES ($1, $2, $3, 'Operator')",
                        Uuid::now_v7(),
                        request,
                        pause,
                    )
                )
                .await
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "INSERT INTO world_play_pause_triggers (id, kind) VALUES ($1, 'Operator')",
                        Uuid::now_v7(),
                    )
                )
                .await
            );
            assert!(
                refused(
                    conn,
                    sqlx::query!(
                        "INSERT INTO world_play_pause_triggers (id, request_id, kind)
                         VALUES ($1, $2, 'Takedown')",
                        Uuid::now_v7(),
                        request,
                    )
                )
                .await,
                "a takedown that names no moderation action"
            );

            // And the idempotence a retried takedown hook relies on.
            let action = Uuid::now_v7();
            let takedown = |id: Uuid| {
                sqlx::query!(
                    "INSERT INTO world_play_pause_triggers
                         (id, request_id, kind, moderation_action_id)
                     VALUES ($1, $2, 'Takedown', $3)",
                    id,
                    request,
                    action,
                )
            };
            takedown(Uuid::now_v7()).execute(&mut *conn).await.unwrap();
            assert!(refused(conn, takedown(Uuid::now_v7())).await);
        })
    });
}

/// FR-053 and research R8: the record outlives the world; the live-play mark
/// does not.
#[test]
fn deleting_a_world_keeps_its_pauses_and_takes_its_live_play_mark() {
    let f = fixture();
    in_rolled_back_transaction(move |conn| {
        Box::pin(async move {
            let pause = Uuid::now_v7();
            let request = Uuid::now_v7();
            pause_sql(pause, f.world, f.operator, "abuse")
                .execute(&mut *conn)
                .await
                .unwrap();
            request_sql(request, f.world)
                .execute(&mut *conn)
                .await
                .unwrap();
            sqlx::query!(
                "INSERT INTO world_live_play (world_id, last_beat_at) VALUES ($1, now())",
                f.world
            )
            .execute(&mut *conn)
            .await
            .unwrap();

            sqlx::query!("DELETE FROM worlds WHERE id = $1", f.world)
                .execute(&mut *conn)
                .await
                .expect("a paused world can still be deleted");

            let world = f.world;
            assert_eq!(
                sqlx::query_scalar!(
                    r#"SELECT count(*) AS "n!" FROM world_play_pauses WHERE world_id = $1"#,
                    world
                )
                .fetch_one(&mut *conn)
                .await
                .unwrap(),
                1
            );
            assert_eq!(
                sqlx::query_scalar!(
                    r#"SELECT count(*) AS "n!" FROM world_play_pause_requests WHERE world_id = $1"#,
                    world
                )
                .fetch_one(&mut *conn)
                .await
                .unwrap(),
                1
            );
            assert_eq!(
                sqlx::query_scalar!(
                    r#"SELECT count(*) AS "n!" FROM world_live_play WHERE world_id = $1"#,
                    world
                )
                .fetch_one(&mut *conn)
                .await
                .unwrap(),
                0
            );
        })
    });
}

/// How many of this migration's tables, enums and functions exist.
async fn objects(conn: &mut PgConnection) -> (i64, i64, i64) {
    let tables = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM pg_tables
           WHERE schemaname = 'public' AND tablename IN
             ('world_play_pauses', 'world_play_pause_requests',
              'world_play_pause_triggers', 'world_live_play')"#
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let types = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM pg_type
           WHERE typname IN ('PauseRequestState', 'PauseTriggerKind')"#
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let functions = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM pg_proc WHERE proname IN
             ('world_play_pauses_only_lift', 'world_play_pause_requests_decided_is_final',
              'world_play_pause_triggers_append_only')"#
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (tables, types, functions)
}

/// `down.sql` drops every table, enum and function `up.sql` made, and `up.sql`
/// runs again after it. Rolled back, as `settings_migration_tests` is.
#[test]
fn down_leaves_nothing_behind() {
    in_rolled_back_transaction(|conn| {
        Box::pin(async move {
            // Take the locks the cycle needs in one order before it needs them:
            // `worlds` first (dropping `world_live_play`'s foreign key locks it),
            // then this migration's tables. A test elsewhere deleting a world
            // takes `worlds` before `world_live_play`, so the same order cannot
            // deadlock against it.
            sqlx::raw_sql(
                "LOCK TABLE worlds IN SHARE ROW EXCLUSIVE MODE; \
                 LOCK TABLE world_play_pauses, world_play_pause_triggers, \
                            world_play_pause_requests, world_live_play IN ACCESS EXCLUSIVE MODE;",
            )
            .execute(&mut *conn)
            .await
            .expect("lock");

            assert_eq!(
                objects(conn).await,
                (4, 2, 3),
                "the migration has not run; this test would pass by not running"
            );

            sqlx::raw_sql(DOWN)
                .execute(&mut *conn)
                .await
                .expect("down.sql runs");
            assert_eq!(
                objects(conn).await,
                (0, 0, 0),
                "down.sql left something behind"
            );
            assert!(
                sqlx::query_scalar!(
                    r#"SELECT count(*) AS "n!" FROM pg_tables
                       WHERE schemaname = 'public' AND tablename = 'worlds'"#
                )
                .fetch_one(&mut *conn)
                .await
                .unwrap()
                    == 1,
                "down.sql took a table it did not create"
            );

            sqlx::raw_sql(UP)
                .execute(&mut *conn)
                .await
                .expect("up.sql runs after down.sql");
            assert_eq!(objects(conn).await, (4, 2, 3));
        })
    });
}
