//! The checkout's test database, for the companion's tests.
//!
//! The same database the server's tests use (`TEST_DATABASE_URL`, which
//! `make test-rust STACK=checkout` sets), created and migrated from the
//! server's migrations under the same advisory lock the server's tests take,
//! so the two never migrate it at once. The companion does not depend on the
//! server crate; it reads the migration files.

use std::sync::OnceLock;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection as _, PgConnection, PgPool};
use uuid::Uuid;

use crate::db::{COMPANION_ROLE, Db};

/// The lock the server's test support takes to migrate (`"tftestdb"`).
const LOCK_KEY: i64 = 0x7466_7465_7374_6462;

fn url() -> String {
    std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        panic!(
            "TEST_DATABASE_URL is not set: run these with \
             `make test-rust STACK=checkout ARGS=\"-p thunderforge-discord\"`"
        )
    })
}

fn with_database(url: &str, name: &str) -> String {
    let (base, _) = url.rsplit_once('/').expect("a database URL");
    format!("{base}/{name}")
}

/// The test database's URL, created and migrated once per test binary.
pub fn test_url() -> String {
    static PREPARED: OnceLock<String> = OnceLock::new();
    PREPARED
        .get_or_init(|| {
            let url = url();
            let name = url.rsplit('/').next().unwrap_or_default().to_owned();
            assert!(
                name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && name != "thunderforge"
                    && !name.starts_with("thunderforge_e2e"),
                "refusing to test against `{name}`"
            );
            let prepare_url = url.clone();
            std::thread::spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a runtime")
                    .block_on(prepare(&prepare_url, &name));
            })
            .join()
            .expect("preparing the test database");
            url
        })
        .clone()
}

async fn prepare(url: &str, name: &str) {
    let mut maintenance = PgConnection::connect(&with_database(url, "postgres"))
        .await
        .expect("reach Postgres");
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut maintenance)
        .await
        .expect("the test database lock");
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(name)
            .fetch_one(&mut maintenance)
            .await
            .expect("look for the test database");
    if !exists {
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .execute(&mut maintenance)
            .await
            .expect("create the test database");
    }
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../thunderforge-server/migrations");
    let migrator = sqlx::migrate::Migrator::new(dir)
        .await
        .expect("read the server's migrations");
    let mut conn = PgConnection::connect(url).await.expect("the test database");
    migrator
        .run(&mut conn)
        .await
        .expect("migrate the test database");
    let _ = conn.close().await;
    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(LOCK_KEY)
        .execute(&mut maintenance)
        .await;
    let _ = maintenance.close().await;
}

/// A pool as the test database's owner: the test plays the server with it.
pub async fn admin() -> PgPool {
    PgPoolOptions::new()
        .max_connections(2)
        .connect(&test_url())
        .await
        .expect("an admin pool")
}

/// A LOGIN role in `thunderforge_discord`, as an operator makes one, and the
/// companion's database connected as it. Drop it with [`Companion::drop_role`].
pub struct Companion {
    pub db: Db,
    pub options: PgConnectOptions,
    name: String,
}

impl Companion {
    pub async fn new() -> Self {
        let name = format!("tf_discord_test_{}", Uuid::new_v4().simple());
        let password = Uuid::new_v4().simple().to_string();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE ROLE {name} LOGIN PASSWORD '{password}' IN ROLE {COMPANION_ROLE}"
        )))
        .execute(&admin().await)
        .await
        .expect("make the companion's login role");
        let options: PgConnectOptions = test_url().parse().expect("the test URL");
        let options = options.username(&name).password(&password);
        let db = Db::connect(options.clone(), COMPANION_ROLE)
            .await
            .expect("the companion connects as its role");
        Self { db, options, name }
    }

    pub async fn drop_role(self) {
        self.db.pool().close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP ROLE IF EXISTS {}",
            self.name
        )))
        .execute(&admin().await)
        .await
        .expect("drop the companion's login role");
    }
}
