//! Spec 127 T023: the request pool's sessions carry statement,
//! idle-in-transaction and lock budgets, and a long job raises its own.

use std::time::{Duration, Instant};

use sqlx::Connection as _;

use super::session_budgets::{SessionBudgets, connect_options, long_job};

fn pool(budgets: SessionBudgets) -> sqlx::PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .min_connections(0)
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_lazy_with(
            connect_options(&crate::test_support::test_database_url(), &budgets)
                .expect("the test database url parses"),
        )
}

fn short() -> SessionBudgets {
    SessionBudgets {
        statement: Duration::from_secs(1),
        idle_in_transaction: Duration::from_secs(1),
        lock: Duration::from_secs(1),
    }
}

fn sqlstate(e: &sqlx::Error) -> Option<String> {
    e.as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.to_string())
}

/// A row of our own to lock, in a table only these tests use.
async fn lockable_row(pool: &sqlx::PgPool) -> i64 {
    // One at a time: two sessions creating it at once can both pass the
    // `IF NOT EXISTS` check, and the later one fails on `pg_type`.
    let mut tx = pool.begin().await.expect("begin");
    sqlx::query("SELECT pg_advisory_xact_lock(127)")
        .execute(&mut *tx)
        .await
        .expect("one at a time");
    sqlx::query("CREATE TABLE IF NOT EXISTS spec127_lock_probe (id BIGINT PRIMARY KEY)")
        .execute(&mut *tx)
        .await
        .expect("table");
    tx.commit().await.expect("commit");
    let id = (uuid::Uuid::now_v7().as_u128() & 0x7fff_ffff_ffff) as i64;
    sqlx::query("INSERT INTO spec127_lock_probe (id) VALUES ($1)")
        .bind(id)
        .execute(pool)
        .await
        .expect("row");
    id
}

#[tokio::test]
async fn a_statement_over_budget_is_cancelled_and_the_pool_serves_the_next() {
    let pool = pool(short());
    let started = Instant::now();
    let err = sqlx::query("SELECT pg_sleep(3)")
        .execute(&pool)
        .await
        .expect_err("cancelled");
    assert_eq!(sqlstate(&err).as_deref(), Some("57014"), "{err}");
    assert!(started.elapsed() < Duration::from_millis(2500));
    let one: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&pool)
        .await
        .expect("next");
    assert_eq!(one, 1);
}

#[tokio::test]
async fn a_transaction_left_idle_is_ended_and_its_lock_released() {
    let pool = pool(short());
    let id = lockable_row(&pool).await;
    let mut conn = pool.acquire().await.expect("conn");
    let mut tx = conn.begin().await.expect("begin");
    sqlx::query("SELECT id FROM spec127_lock_probe WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *tx)
        .await
        .expect("lock");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let err = sqlx::query("SELECT 1")
        .execute(&mut *tx)
        .await
        .expect_err("the idle transaction was ended");
    let code = sqlstate(&err);
    assert!(
        code.as_deref().is_none_or(|c| c == "25P03" || c == "57P01"),
        "{err}"
    );
    drop(tx);
    drop(conn);
    // The lock went with it: another session takes it at once.
    let mut other = pool.begin().await.expect("begin");
    sqlx::query("SELECT id FROM spec127_lock_probe WHERE id = $1 FOR UPDATE NOWAIT")
        .bind(id)
        .execute(&mut *other)
        .await
        .expect("the row is free");
}

#[tokio::test]
async fn waiting_on_a_held_row_lock_fails_after_the_lock_budget() {
    // The statement budget well above the lock budget: equal, they race,
    // and the statement timeout (57014) can win.
    let pool = pool(SessionBudgets {
        idle_in_transaction: Duration::from_secs(30),
        statement: Duration::from_secs(10),
        ..short()
    });
    let id = lockable_row(&pool).await;
    let mut holder = pool.begin().await.expect("begin");
    sqlx::query("SELECT id FROM spec127_lock_probe WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *holder)
        .await
        .expect("lock");
    let mut waiter = pool.begin().await.expect("begin");
    let started = Instant::now();
    let err = sqlx::query("SELECT id FROM spec127_lock_probe WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *waiter)
        .await
        .expect_err("gave up waiting");
    assert_eq!(sqlstate(&err).as_deref(), Some("55P03"), "{err}");
    assert!(started.elapsed() < Duration::from_millis(2500));
    holder.rollback().await.expect("rollback");
}

#[tokio::test]
async fn a_long_job_raises_its_own_statement_budget() {
    let pool = pool(short());
    let mut tx = pool.begin().await.expect("begin");
    long_job(&mut tx).await.expect("raised");
    sqlx::query("SELECT pg_sleep(3)")
        .execute(&mut *tx)
        .await
        .expect("a long job may take longer");
    tx.commit().await.expect("commit");
}

#[test]
fn the_budgets_default_to_the_contract_and_read_the_environment() {
    let d = SessionBudgets::from_lookup(|_| None);
    assert_eq!(d.statement, Duration::from_secs(30));
    assert_eq!(d.idle_in_transaction, Duration::from_secs(60));
    assert_eq!(d.lock, Duration::from_secs(10));
    let set = SessionBudgets::from_lookup(|k| match k {
        "THUNDERFORGE_DB_STATEMENT_TIMEOUT_SECS" => Some("5".into()),
        "THUNDERFORGE_DB_IDLE_TX_TIMEOUT_SECS" => Some("7".into()),
        "THUNDERFORGE_DB_LOCK_TIMEOUT_SECS" => Some("nonsense".into()),
        _ => None,
    });
    assert_eq!(set.statement, Duration::from_secs(5));
    assert_eq!(set.idle_in_transaction, Duration::from_secs(7));
    assert_eq!(
        set.lock,
        Duration::from_secs(10),
        "a bad value keeps the default"
    );
}
