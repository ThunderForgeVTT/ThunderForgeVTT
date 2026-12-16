//! Spec 109 (T007): the baseline, one test per row of
//! `specs/109-sqlx-cutover/contracts/operations.md` §1.
//!
//! Each test gets its own throwaway database next to the test database.
//! "Migrated by Diesel" is reproduced as Diesel leaves it: the full schema,
//! plus `__diesel_schema_migrations` holding each migration's digits as text
//! (with their leading zeros), and no sqlx table.

use super::baseline::{Baseline, BaselineError, DIESEL_TABLE, SQLX_TABLE, migrate};
use crate::test_support::try_test_database_url;
use sqlx::migrate::Migrator;
use sqlx::{Connection, PgConnection, Row};
use std::path::{Path, PathBuf};

/// SQL built at run time (scratch database and bookkeeping table names, all
/// ours): sqlx 0.9 asks for that to be marked as audited.
macro_rules! dyn_sql {
    ($($t:tt)*) => { sqlx::AssertSqlSafe(format!($($t)*)) };
}

fn migrations_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations")
}

/// Every shipped migration's version as Diesel wrote it: the file name's digits.
fn diesel_versions() -> Vec<String> {
    let mut versions: Vec<String> = std::fs::read_dir(migrations_dir())
        .expect("migrations")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".sql") && !name.ends_with(".down.sql"))
        .filter_map(|name| name.split_once('_').map(|(digits, _)| digits.to_owned()))
        .collect();
    versions.sort();
    versions.dedup();
    versions
}

/// A scratch database, dropped when the test ends.
struct Scratch {
    admin_url: String,
    name: String,
    url: String,
}

impl Scratch {
    async fn new() -> Option<Self> {
        let admin_url = try_test_database_url()?;
        let name = format!("tf_baseline_{}", uuid::Uuid::new_v4().simple());
        let mut admin = PgConnection::connect(&admin_url).await.ok()?;
        sqlx::query(dyn_sql!("CREATE DATABASE \"{name}\""))
            .execute(&mut admin)
            .await
            .ok()?;
        let url = crate::test_support::with_database_name(&admin_url, &name);
        Some(Self {
            admin_url,
            name,
            url,
        })
    }

    async fn connect(&self) -> PgConnection {
        PgConnection::connect(&self.url)
            .await
            .expect("scratch database")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let (admin_url, name) = (self.admin_url.clone(), self.name.clone());
        // Drop runs outside the test's runtime: a small one of our own.
        let _ = std::thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(async move {
                    if let Ok(mut admin) = PgConnection::connect(&admin_url).await {
                        let _ = sqlx::query(dyn_sql!(
                            "DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"
                        ))
                        .execute(&mut admin)
                        .await;
                    }
                });
        })
        .join();
    }
}

async fn migrator() -> Migrator {
    Migrator::new(migrations_dir())
        .await
        .expect("migrations resolve")
}

/// Leave `conn`'s database as Diesel would have: schema applied up to and
/// including `upto` migrations, Diesel's table, no sqlx table.
async fn as_diesel_left_it(conn: &mut PgConnection, upto: usize) {
    let versions = diesel_versions();
    let target: i64 = versions[upto - 1].parse().expect("digits");
    migrator()
        .await
        .run_to(target, &mut *conn)
        .await
        .expect("schema");
    sqlx::query(dyn_sql!("DROP TABLE {SQLX_TABLE}"))
        .execute(&mut *conn)
        .await
        .expect("drop sqlx table");
    sqlx::query(dyn_sql!(
        "CREATE TABLE {DIESEL_TABLE} (version VARCHAR(50) PRIMARY KEY NOT NULL, \
         run_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP)"
    ))
    .execute(&mut *conn)
    .await
    .expect("diesel table");
    for version in &versions[..upto] {
        sqlx::query(dyn_sql!("INSERT INTO {DIESEL_TABLE} (version) VALUES ($1)"))
            .bind(version)
            .execute(&mut *conn)
            .await
            .expect("diesel row");
    }
}

/// Everything that is not bookkeeping, as one comparable string.
async fn fingerprint(conn: &mut PgConnection) -> String {
    let rows = sqlx::query(
        "SELECT table_name || '.' || column_name || ':' || data_type AS c \
         FROM information_schema.columns WHERE table_schema = 'public' \
         AND table_name NOT IN ('_sqlx_migrations', '__diesel_schema_migrations') \
         ORDER BY 1",
    )
    .fetch_all(&mut *conn)
    .await
    .expect("columns");
    let mut out: Vec<String> = rows.iter().map(|r| r.get::<String, _>("c")).collect();
    let counts = sqlx::query(
        "SELECT count(*) AS n FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'public' AND c.relkind IN ('r', 'i') \
         AND c.relname NOT LIKE '\\_sqlx\\_migrations%' AND c.relname NOT LIKE '\\_\\_diesel\\_schema\\_migrations%'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("relations");
    out.push(format!("relations={}", counts.get::<i64, _>("n")));
    out.join("\n")
}

async fn sqlx_rows(conn: &mut PgConnection) -> i64 {
    sqlx::query(dyn_sql!("SELECT count(*) AS n FROM {SQLX_TABLE}"))
        .fetch_one(&mut *conn)
        .await
        .expect("count")
        .get("n")
}

#[tokio::test]
async fn an_empty_database_gets_every_migration() {
    let Some(db) = Scratch::new().await else {
        return;
    };
    let mut conn = db.connect().await;
    let (outcome, applied) = migrate(&mut conn, &migrator().await)
        .await
        .expect("migrates");
    assert_eq!(outcome, Baseline::Fresh);
    assert_eq!(applied, diesel_versions().len());
}

#[tokio::test]
async fn a_database_diesel_brought_up_to_date_runs_nothing_and_changes_nothing() {
    let Some(db) = Scratch::new().await else {
        return;
    };
    let mut conn = db.connect().await;
    let all = diesel_versions().len();
    as_diesel_left_it(&mut conn, all).await;
    sqlx::query("INSERT INTO users (id, email, display_name) VALUES (gen_random_uuid(), 'keep@example.invalid', 'Keep')")
        .execute(&mut conn)
        .await
        .ok();
    let before = fingerprint(&mut conn).await;
    let users_before: i64 = sqlx::query("SELECT count(*) AS n FROM users")
        .fetch_one(&mut conn)
        .await
        .expect("users")
        .get("n");

    let (outcome, applied) = migrate(&mut conn, &migrator().await)
        .await
        .expect("migrates");
    assert_eq!(outcome, Baseline::Recorded(all));
    assert_eq!(applied, 0, "nothing runs twice");
    assert_eq!(fingerprint(&mut conn).await, before, "schema unchanged");
    let users_after: i64 = sqlx::query("SELECT count(*) AS n FROM users")
        .fetch_one(&mut conn)
        .await
        .expect("users")
        .get("n");
    assert_eq!(users_after, users_before, "no row changed");
    let diesel_rows: i64 = sqlx::query(dyn_sql!("SELECT count(*) AS n FROM {DIESEL_TABLE}"))
        .fetch_one(&mut conn)
        .await
        .expect("diesel")
        .get("n");
    assert_eq!(
        diesel_rows as usize, all,
        "Diesel's history is left in place"
    );
}

#[tokio::test]
async fn a_database_behind_gets_only_what_it_lacks() {
    let Some(db) = Scratch::new().await else {
        return;
    };
    let mut conn = db.connect().await;
    let all = diesel_versions().len();
    as_diesel_left_it(&mut conn, all - 3).await;
    let (outcome, applied) = migrate(&mut conn, &migrator().await)
        .await
        .expect("migrates");
    assert_eq!(outcome, Baseline::Recorded(all - 3));
    assert_eq!(applied, 3);
    assert_eq!(sqlx_rows(&mut conn).await as usize, all);
}

#[tokio::test]
async fn a_second_start_writes_nothing() {
    let Some(db) = Scratch::new().await else {
        return;
    };
    let mut conn = db.connect().await;
    as_diesel_left_it(&mut conn, diesel_versions().len()).await;
    let m = migrator().await;
    migrate(&mut conn, &m).await.expect("first start");
    let rows = sqlx_rows(&mut conn).await;
    let (outcome, applied) = migrate(&mut conn, &m).await.expect("second start");
    assert_eq!(outcome, Baseline::AlreadyOurs);
    assert_eq!(applied, 0);
    assert_eq!(sqlx_rows(&mut conn).await, rows);
}

#[tokio::test]
async fn a_version_diesel_ran_that_we_do_not_ship_refuses_by_name() {
    let Some(db) = Scratch::new().await else {
        return;
    };
    let mut conn = db.connect().await;
    as_diesel_left_it(&mut conn, diesel_versions().len()).await;
    sqlx::query(dyn_sql!(
        "INSERT INTO {DIESEL_TABLE} (version) VALUES ('29991231235959')"
    ))
    .execute(&mut conn)
    .await
    .expect("a version from the future");
    let err = migrate(&mut conn, &migrator().await)
        .await
        .expect_err("refuses");
    assert!(
        matches!(&err, BaselineError::Unshipped(v) if v == "29991231235959"),
        "{err}"
    );
    assert!(err.to_string().contains("29991231235959"));
    let present: bool =
        sqlx::query("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL AS p")
            .fetch_one(&mut conn)
            .await
            .expect("lookup")
            .get("p");
    assert!(!present, "nothing written when refusing");
}

#[tokio::test]
async fn an_applied_migration_edited_since_refuses_by_name() {
    let Some(db) = Scratch::new().await else {
        return;
    };
    let mut conn = db.connect().await;
    let m = migrator().await;
    migrate(&mut conn, &m).await.expect("first start");
    let edited = m
        .iter()
        .find(|x| x.migration_type.is_up_migration())
        .expect("one")
        .version;
    sqlx::query(dyn_sql!(
        "UPDATE {SQLX_TABLE} SET checksum = '\\x00' WHERE version = $1"
    ))
    .bind(edited)
    .execute(&mut conn)
    .await
    .expect("tamper");
    let err = migrate(&mut conn, &m).await.expect_err("refuses");
    assert!(err.to_string().contains(&edited.to_string()), "{err}");
}
