//! Spec 109 (FR-008–FR-011, research R10): bring a database that Diesel
//! migrated under the sqlx migrator without running anything twice.
//!
//! Diesel records each migration it applied in `__diesel_schema_migrations`
//! by the digits of its name; the cut-over migrations are named by the same
//! digits (`scripts/sqlx-rename-migrations.mjs`), so every recorded version
//! is a migration the migrator ships. On the first start against such a
//! database this records exactly those versions in the migrator's own table,
//! as skipped, in one transaction; the migrator then applies whatever Diesel
//! had not. Diesel's table is read, never written, so the previous image can
//! still start after a rollback.

use sqlx::migrate::{Migrate, MigrateError, Migrator};
use sqlx::{Acquire, PgConnection, Row};

/// The migrator's bookkeeping table (sqlx's default name).
pub const SQLX_TABLE: &str = "_sqlx_migrations";
/// Diesel's bookkeeping table.
pub const DIESEL_TABLE: &str = "__diesel_schema_migrations";

/// What the baseline found and did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Baseline {
    /// The migrator's table already exists: nothing to do.
    AlreadyOurs,
    /// Neither table exists: an empty database, the migrator builds it all.
    Fresh,
    /// Diesel's history was recorded for the migrator: this many versions.
    Recorded(usize),
}

#[derive(Debug, thiserror::Error)]
pub enum BaselineError {
    #[error("migration {0} is recorded by Diesel but not shipped; refusing to guess what it was")]
    Unshipped(String),
    #[error("Diesel recorded a version that is not a number: {0:?}")]
    BadVersion(String),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Migrate(#[from] MigrateError),
}

async fn table_exists(conn: &mut PgConnection, table: &str) -> Result<bool, sqlx::Error> {
    let row = sqlx::query("SELECT to_regclass($1) IS NOT NULL AS present")
        .bind(format!("public.{table}"))
        .fetch_one(&mut *conn)
        .await?;
    row.try_get::<bool, _>("present")
}

/// Record Diesel's history for `migrator`, if this database has one and the
/// migrator has none yet. Run before `migrator.run`.
pub async fn baseline(
    conn: &mut PgConnection,
    migrator: &Migrator,
) -> Result<Baseline, BaselineError> {
    if table_exists(conn, SQLX_TABLE).await? {
        return Ok(Baseline::AlreadyOurs);
    }
    if !table_exists(conn, DIESEL_TABLE).await? {
        return Ok(Baseline::Fresh);
    }

    let recorded: Vec<String> =
        sqlx::query("SELECT version FROM __diesel_schema_migrations ORDER BY version")
            .fetch_all(&mut *conn)
            .await?
            .iter()
            .map(|row| row.try_get::<String, _>("version"))
            .collect::<Result<_, _>>()?;

    // Every recorded version must be a migration we ship, before anything is
    // written: a database ahead of this image, or one whose history was
    // edited, is refused whole.
    let mut shipped = Vec::with_capacity(recorded.len());
    for version in &recorded {
        let number: i64 = version
            .parse()
            .map_err(|_| BaselineError::BadVersion(version.clone()))?;
        let migration = migrator
            .iter()
            .find(|m| m.version == number && !m.migration_type.is_down_migration())
            .ok_or_else(|| BaselineError::Unshipped(version.clone()))?;
        shipped.push(migration);
    }

    let mut tx = conn.begin().await?;
    tx.ensure_migrations_table(SQLX_TABLE).await?;
    for migration in &shipped {
        tx.skip(SQLX_TABLE, migration).await?;
    }
    tx.commit().await?;
    Ok(Baseline::Recorded(shipped.len()))
}

/// Baseline, then apply what is pending: what the server does at start and
/// `thunderforge migrate` does on its own (contracts §1–§2). Returns the
/// baseline's outcome and how many migrations ran.
pub async fn migrate(
    conn: &mut PgConnection,
    migrator: &Migrator,
) -> Result<(Baseline, usize), BaselineError> {
    let outcome = baseline(conn, migrator).await?;
    let before = applied_count(conn).await?;
    migrator.run(&mut *conn).await?;
    let after = applied_count(conn).await?;
    Ok((outcome, after.saturating_sub(before)))
}

/// What `migrator` would apply, without writing anything (`thunderforge
/// migrate --check`): read from the migrator's table if there is one,
/// otherwise from Diesel's, otherwise everything.
pub async fn pending(
    conn: &mut PgConnection,
    migrator: &Migrator,
) -> Result<Vec<i64>, BaselineError> {
    let applied: std::collections::BTreeSet<i64> = if table_exists(conn, SQLX_TABLE).await? {
        sqlx::query("SELECT version FROM _sqlx_migrations")
            .fetch_all(&mut *conn)
            .await?
            .iter()
            .map(|row| row.try_get::<i64, _>("version"))
            .collect::<Result<_, _>>()?
    } else if table_exists(conn, DIESEL_TABLE).await? {
        let mut set = std::collections::BTreeSet::new();
        for row in sqlx::query("SELECT version FROM __diesel_schema_migrations")
            .fetch_all(&mut *conn)
            .await?
        {
            let text: String = row.try_get("version")?;
            set.insert(
                text.parse()
                    .map_err(|_| BaselineError::BadVersion(text.clone()))?,
            );
        }
        set
    } else {
        Default::default()
    };
    Ok(migrator
        .iter()
        .filter(|m| !m.migration_type.is_down_migration() && !applied.contains(&m.version))
        .map(|m| m.version)
        .collect())
}

/// Connect to `url` and migrate with the embedded migrations: the server's
/// start and `thunderforge migrate`. Returns the log lines.
pub async fn migrate_url(url: &str) -> Result<String, BaselineError> {
    use sqlx::Connection as _;
    let mut conn = PgConnection::connect(url).await?;
    let (outcome, applied) = migrate(&mut conn, &super::MIGRATOR).await?;
    Ok(describe(&outcome, applied))
}

async fn applied_count(conn: &mut PgConnection) -> Result<usize, sqlx::Error> {
    if !table_exists(conn, SQLX_TABLE).await? {
        return Ok(0);
    }
    let row = sqlx::query("SELECT count(*) AS n FROM _sqlx_migrations")
        .fetch_one(&mut *conn)
        .await?;
    Ok(usize::try_from(row.try_get::<i64, _>("n")?).unwrap_or(0))
}

/// The log line for an outcome (contracts §1).
pub fn describe(outcome: &Baseline, applied: usize) -> String {
    let mut lines = Vec::new();
    if let Baseline::Recorded(n) = outcome {
        lines.push(format!("migrations: baselined {n} from Diesel"));
    }
    lines.push(if applied == 0 {
        "migrations: up to date".to_owned()
    } else {
        format!("migrations: applied {applied}")
    });
    lines.join("\n")
}
