//! Spec 002: shared test fixtures for integration tests that need a real
//! `AppState` (DB pool) — and, for storage tests, a real RustFS instance.
//!
//! # The test database
//!
//! Tests do **not** use the development database. They connect to their own,
//! `thunderforge_test` by default, which [`test_database_url`] creates and
//! migrates the first time a test binary asks for it:
//!
//! - `TEST_DATABASE_URL`, when set, names it outright;
//! - otherwise it is `DATABASE_URL` (from the environment or `.env`) with the
//!   database name replaced by `thunderforge_test`;
//! - otherwise `postgres://postgres:password@localhost:5432/thunderforge_test`.
//!
//! It refuses to run against the development database's name, or against an
//! e2e shard's. Sharing the development database is what let `cargo test`
//! and an e2e run fight over the same global settings rows, and what left
//! a quarter of a million test users in it.
//!
//! `make test-db-reset` drops it; the next test recreates it.
//!
//! Tests that need RustFS (`docker compose up -d rustfs`) are responsible for
//! skipping/failing clearly if it is not reachable; this module does not gate
//! on that itself.

use std::sync::{Once, OnceLock};

use tower_cookies::Key;

use crate::config::{Config, Directories};
use crate::state::AppState;

/// The database tests use when nothing names another.
pub const TEST_DATABASE_NAME: &str = "thunderforge_test";

/// Loads `.env` into the process environment, **once** per test binary.
///
/// Every test that wants `.env` must come through here rather than calling
/// `dotenvy::dotenv()` itself. `dotenv()` sets every variable in the file that
/// is not set *at that moment* — so a test that had unset one (through
/// `settings::test_env::temp_env`) could find it put back halfway through by a
/// neighbour's `dotenv()` on another thread. That is exactly how
/// `settings::resolver`'s `a_row_beats_the_default_and_no_row_falls_back_to_it`
/// flaked: `.env` carries `SYNC_GITHUB_APP_SLUG`, and `github_app.sync.slug`
/// resolved from the environment in the middle of the test that had removed
/// it. After the first call this does nothing, and `test_env::lock()` calls it
/// before it hands out the lock, so the file is read before any test changes
/// the environment rather than during.
pub fn load_dotenv() {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| {
        dotenvy::dotenv().ok();
    });
}

/// Why no test database could be had.
#[derive(Debug, Clone)]
pub enum TestDatabaseError {
    /// The URL names a database tests must never touch. Always a panic, even
    /// for the tests that otherwise skip when no database is reachable.
    Refused(String),
    /// Postgres could not be reached, or the database not created or migrated.
    Unavailable(String),
}

/// The database name in a Postgres URL (`postgres://u:p@host:port/name?x=y`).
pub fn database_name(url: &str) -> Option<&str> {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (_, path) = after_scheme.split_once('/')?;
    let name = path.split(['?', '#']).next().unwrap_or("");
    (!name.is_empty()).then_some(name)
}

/// `url` with its database name replaced (or added).
pub fn with_database_name(url: &str, name: &str) -> String {
    let (scheme, after_scheme) = url.split_once("://").unwrap_or(("postgres", url));
    let (authority, query) = match after_scheme.split_once('/') {
        Some((authority, path)) => (
            authority,
            path.find(['?', '#']).map_or("", |at| &path[at..]),
        ),
        None => (after_scheme, ""),
    };
    format!("{scheme}://{authority}/{name}{query}")
}

/// Which URL tests would use, from these inputs — split out so the rule can be
/// tested without touching the process environment.
pub fn choose_test_database_url(
    test_database_url: Option<&str>,
    database_url: Option<&str>,
) -> Result<String, TestDatabaseError> {
    let chosen = match (test_database_url, database_url) {
        (Some(explicit), _) if !explicit.trim().is_empty() => explicit.trim().to_string(),
        (_, Some(dev)) if !dev.trim().is_empty() => {
            with_database_name(dev.trim(), TEST_DATABASE_NAME)
        }
        _ => format!("postgres://postgres:password@localhost:5432/{TEST_DATABASE_NAME}"),
    };

    let name = database_name(&chosen).unwrap_or("");
    let dev_name = database_url.and_then(database_name);
    let refused = name.is_empty()
        || name == "thunderforge"
        || name.starts_with("thunderforge_e2e")
        || (Some(name) == dev_name && test_database_url.is_some());
    if refused {
        return Err(TestDatabaseError::Refused(format!(
            "refusing to run tests against the database `{name}`: tests get their own \
             (`{TEST_DATABASE_NAME}` by default; set TEST_DATABASE_URL to another \
             that is neither the development database nor an e2e shard's)"
        )));
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(TestDatabaseError::Refused(format!(
            "the test database name `{name}` must be letters, digits and underscores"
        )));
    }
    Ok(chosen)
}

/// Create the database if it is missing and run any pending migrations, under
/// an advisory lock so two test binaries starting at once do not both try.
///
/// On a thread with its own runtime: the caller may be a plain `#[test]` or
/// already inside a Tokio runtime, where blocking on another future would
/// panic.
fn ensure_test_database(url: &str) -> Result<(), TestDatabaseError> {
    let url = url.to_owned();
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestDatabaseError::Unavailable(format!("a runtime: {e}")))?
            .block_on(prepare(&url))
    })
    .join()
    .map_err(|_| TestDatabaseError::Unavailable("the preparing thread panicked".to_owned()))?
}

async fn prepare(url: &str) -> Result<(), TestDatabaseError> {
    use sqlx::Connection as _;
    let unavailable = |what: &str, e: &dyn std::fmt::Display| {
        TestDatabaseError::Unavailable(format!("{what}: {e}"))
    };
    let name = database_name(url).unwrap_or(TEST_DATABASE_NAME).to_string();
    let maintenance_url = with_database_name(url, "postgres");
    let mut maintenance = sqlx::PgConnection::connect(&maintenance_url)
        .await
        .map_err(|e| unavailable("could not reach Postgres to prepare the test database", &e))?;

    // Any fixed number: it only has to be the same in every test binary.
    const LOCK_KEY: i64 = 0x7466_7465_7374_6462; // "tftestdb"
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut maintenance)
        .await
        .map_err(|e| unavailable("could not take the test database lock", &e))?;

    let result = async {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
                .bind(&name)
                .fetch_one(&mut maintenance)
                .await
                .map_err(|e| unavailable("could not look for the test database", &e))?;
        if !exists {
            // The name was checked to be `[A-Za-z0-9_]+` when it was chosen.
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
                .execute(&mut maintenance)
                .await
                .map_err(|e| unavailable("could not create the test database", &e))?;
        }

        // The migrator, read from the directory at run time so a new
        // migration needs no rebuild, behind the same baseline the server
        // runs.
        migrate_with_sqlx(url)
            .await
            .map_err(|e| unavailable("could not migrate the test database", &e))
    }
    .await;

    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(LOCK_KEY)
        .execute(&mut maintenance)
        .await;
    let _ = maintenance.close().await;
    result
}

/// Run the baseline and the migrator.
async fn migrate_with_sqlx(url: &str) -> Result<(), String> {
    use sqlx::Connection as _;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let migrator = sqlx::migrate::Migrator::new(dir)
        .await
        .map_err(|e| format!("could not read crates/thunderforge-server/migrations: {e}"))?;
    let mut conn = sqlx::PgConnection::connect(url)
        .await
        .map_err(|e| e.to_string())?;
    let out = crate::db::baseline::migrate(&mut conn, &migrator)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string());
    let _ = conn.close().await;
    out
}

/// Database work from synchronous test code (a `#[test]`, a
/// `Drop`), on a connection of its own.
///
/// A pooled sqlx connection belongs to the Tokio runtime that opened it and
/// is dead in any other, so code outside the test's runtime must not borrow
/// from `AppState::pg`. This opens one connection on a thread with its own
/// runtime, runs `work` on it, and closes it.
///
/// ```ignore
/// let value = db_sync(|c| Box::pin(async move {
///     sqlx::query_scalar!("SELECT value FROM instance_settings WHERE key = $1", key)
///         .fetch_optional(c).await
/// }));
/// ```
pub fn db_sync<T, F>(work: F) -> T
where
    T: Send + 'static,
    F: for<'c> FnOnce(
            &'c mut sqlx::PgConnection,
        )
            -> std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'c>>
        + Send
        + 'static,
{
    let url = test_database_url();
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for db_sync")
            .block_on(async move {
                use sqlx::Connection as _;
                let mut conn = sqlx::PgConnection::connect(&url)
                    .await
                    .expect("a connection for db_sync");
                let out = work(&mut conn).await;
                let _ = conn.close().await;
                out
            })
    })
    .join()
    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn prepared_test_database() -> &'static Result<String, TestDatabaseError> {
    static PREPARED: OnceLock<Result<String, TestDatabaseError>> = OnceLock::new();
    PREPARED.get_or_init(|| {
        load_dotenv();
        let url = choose_test_database_url(
            std::env::var("TEST_DATABASE_URL").ok().as_deref(),
            std::env::var("DATABASE_URL").ok().as_deref(),
        )?;
        ensure_test_database(&url)?;
        Ok(url)
    })
}

/// The test database's URL, created and migrated if need be. Panics when there
/// is none — a database-backed test with no database has nothing to test.
pub fn test_database_url() -> String {
    match prepared_test_database() {
        Ok(url) => url.clone(),
        Err(TestDatabaseError::Refused(why) | TestDatabaseError::Unavailable(why)) => {
            panic!("{why}")
        }
    }
}

/// For the older tests that skip, rather than fail, when no database is
/// reachable: `None` then. A refused URL still panics — skipping would make
/// pointing the suite at the development database look like it worked.
pub fn try_test_database_url() -> Option<String> {
    match prepared_test_database() {
        Ok(url) => Some(url.clone()),
        Err(TestDatabaseError::Refused(why)) => panic!("{why}"),
        Err(TestDatabaseError::Unavailable(_)) => None,
    }
}

pub fn test_app_state() -> AppState {
    // Load `.env` here, at the one place every database-backed test funnels
    // through, because otherwise whether a test passes depends on **which
    // other tests ran first**.
    //
    // `dotenvy::dotenv()` mutates the process environment, and a dozen test
    // modules call it individually. A test that does not — this function's
    // callers, until now — therefore finds `DATABASE_URL` set or unset purely
    // according to whether some unrelated test in the same binary got there
    // first. Run the whole suite and it usually passes; run one of these
    // tests alone, or after a change reorders the binary, and it fails with
    // `NotPresent`, which reads exactly like a misconfigured machine rather
    // than like the ordering bug it is. Observed both ways in one afternoon.
    //
    // Idempotent and does not override anything already exported, so a CI
    // machine setting `DATABASE_URL` directly keeps its value.
    load_dotenv();

    // Every test builds its own pool, and `cargo test` defaults to one thread
    // per core. A pool that filled itself eagerly would try to open cores x
    // max connections at once — against Postgres's default max_connections
    // of 100 — and fail with "sorry, too many clients already": an
    // environment error that reads exactly like a code failure. So the pool
    // is small and lazy: 4 leaves room for the few tests that genuinely hold
    // more than one connection at a time (the concurrent-join test in
    // `mutations_invites.rs` needs two).
    //
    // No idle timeout, no lifetime and no minimum, so building it spawns no
    // maintenance task: plain `#[test]`s call this outside any runtime, and
    // sqlx needs one only to spawn that task. A test's pool lives seconds.
    //
    // `THUNDERFORGE_TEST_POOL_MAX` and `THUNDERFORGE_TEST_POOL_ACQUIRE_SECS`
    // override the size and the checkout timeout. Run the suite with a pool
    // of 1 and a short timeout to find a request that holds a connection
    // and then asks the pool for another: that waits on itself under load
    // (spec 109 T043), and on a pool of one it fails at once.
    let max = std::env::var("THUNDERFORGE_TEST_POOL_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4);
    let pg = test_pool_of(max);

    let (presence_sender, _) = tokio::sync::broadcast::channel(16);

    AppState {
        config: Config::from_env(),
        directories: Directories::from(std::env::temp_dir().to_str().unwrap().to_string()),
        world_events: std::sync::Arc::new(thunderforge_pg_sockets::WorldRouter::new()),
        presence_sender,
        presence: std::sync::Arc::new(thunderforge_presence::PresenceRegistry::new()),
        key: Key::generate(),
        pg,
        adjudicator: std::sync::Arc::new(thunderforge_crucible::local::LocalAdjudicator),
        // No override: a test that cares about mail sets one, and a test that
        // does not gets an instance with no mail configured — which is what
        // most instances are, and therefore the right default to be tested
        // against.
        mail: crate::mail::MailSeam::from_settings(),
        // No override, for the same reason: a test that cares about where
        // feedback goes sets one, and a test that does not gets an instance
        // with no destination configured — which is what most instances are.
        feedback: crate::feedback::FeedbackSeam::from_settings(),
        // Off, as every test stack runs (spec 086 FR-036).
        telemetry: std::sync::Arc::new(crate::telemetry::TelemetryStatus::off_for_tests()),
        // No maps: a world a test creates starts blank unless the test
        // gives it some (`base_maps::BaseMaps::for_tests`).
        base_maps: std::sync::Arc::default(),
        image_generation: std::sync::Arc::default(),
        dndbeyond: std::sync::Arc::default(),
        assistant_grants: std::sync::Arc::default(),
    }
}

/// A lazy test pool of at most `max` connections, built like
/// [`test_app_state`]'s. The checkout timeout is sqlx's default unless
/// `THUNDERFORGE_TEST_POOL_ACQUIRE_SECS` sets one.
///
/// A test that proves a request uses only the connection it holds swaps
/// `test_pool_of(1)` into its state: any second checkout then waits out the
/// timeout and fails with "Failed to get DB connection".
pub fn test_pool_of(max: u32) -> sqlx::PgPool {
    let mut options = sqlx::postgres::PgPoolOptions::new()
        .max_connections(max)
        .min_connections(0)
        .idle_timeout(None)
        .max_lifetime(None);
    if let Some(secs) = std::env::var("THUNDERFORGE_TEST_POOL_ACQUIRE_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        options = options.acquire_timeout(std::time::Duration::from_secs(secs));
    }
    options.connect_lazy_with(budgeted_test_options())
}

/// Spec 127 T028: test sessions carry the request pool's statement,
/// idle-in-transaction and lock budgets, so a legitimate query that would
/// outlast them in production fails a test first.
fn budgeted_test_options() -> sqlx::postgres::PgConnectOptions {
    crate::db::session_budgets::connect_options(
        &test_database_url(),
        &crate::db::session_budgets::SessionBudgets::from_env(),
    )
    .expect("the test database url parses")
}

/// A pool of one connection with a short checkout timeout, for the tests
/// that prove a request never asks the pool for a second connection while
/// it holds one (spec 109 T043).
pub fn pool_of_one() -> sqlx::PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .min_connections(0)
        .idle_timeout(None)
        .max_lifetime(None)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_lazy_with(budgeted_test_options())
}

/// A connection of the test's own, from a pool apart from the app state's.
///
/// For a test that holds a connection to arrange or inspect rows while it
/// calls the code under test: taken from `state.pg`, it would be one the
/// code under test cannot have, and on a pool of one (see
/// [`test_app_state`]) the call would wait on the test rather than on
/// itself.
pub async fn own_connection() -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, sqlx::Error> {
    test_pool_of(1).acquire().await
}

/// The fixtures (`test_support::pg`).
#[path = "test_support_pg.rs"]
pub mod pg;

/// A tiny valid PNG (1x1 red pixel), for tests that need real
/// non-WebP image bytes to upload/transcode.
pub fn tiny_png_bytes() -> Vec<u8> {
    let img = image::RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

#[cfg(test)]
mod test_database_tests {
    use super::*;

    const DEV: &str = "postgres://postgres:password@localhost/thunderforge";

    #[test]
    fn with_no_override_the_development_url_is_renamed() {
        assert_eq!(
            choose_test_database_url(None, Some(DEV)).unwrap(),
            "postgres://postgres:password@localhost/thunderforge_test"
        );
        assert_eq!(
            choose_test_database_url(None, Some("postgres://u:p@db:5432/dev?sslmode=disable"))
                .unwrap(),
            "postgres://u:p@db:5432/thunderforge_test?sslmode=disable"
        );
        assert_eq!(
            choose_test_database_url(None, None).unwrap(),
            "postgres://postgres:password@localhost:5432/thunderforge_test"
        );
    }

    #[test]
    fn an_explicit_test_database_is_used_as_given() {
        let url = "postgres://postgres:password@localhost/tf_p9_scratch";
        assert_eq!(choose_test_database_url(Some(url), Some(DEV)).unwrap(), url);
    }

    #[test]
    fn the_development_and_e2e_databases_are_refused() {
        for url in [
            DEV,
            "postgres://postgres:password@localhost:5432/thunderforge",
            "postgres://postgres:password@localhost:5432/thunderforge_e2e_0",
            "postgres://postgres:password@localhost:5432/thunderforge_e2e_template",
        ] {
            assert!(
                matches!(
                    choose_test_database_url(Some(url), Some(DEV)),
                    Err(TestDatabaseError::Refused(_))
                ),
                "{url} must be refused"
            );
        }
        // Whatever the development database is called, naming it outright is
        // refused too.
        let dev = "postgres://postgres:password@localhost/my_dev";
        assert!(matches!(
            choose_test_database_url(Some(dev), Some(dev)),
            Err(TestDatabaseError::Refused(_))
        ));
    }

    #[test]
    fn a_name_that_would_need_quoting_is_refused() {
        assert!(matches!(
            choose_test_database_url(Some("postgres://h/bad\"name"), None),
            Err(TestDatabaseError::Refused(_))
        ));
    }
}
