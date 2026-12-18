//! Spec 040 T009 (FR-028): `up.sql` → `down.sql` → `up.sql` leaves the schema
//! exactly as it was.
//!
//! # Why this is worth a test at all
//!
//! A `down.sql` is only ever run by somebody having a bad day — a downgrade, a
//! rolled-back deploy, a developer rewinding to bisect. It is therefore the
//! least-exercised SQL in the repository and the most consequential when it is
//! wrong. The two failures it is written against are a `down` that drops less
//! than `up` created, which makes the next `up` fail on an object that already
//! exists, and a `down` that drops *more*, which takes an unrelated table with
//! it.
//!
//! # Why it runs in a transaction it rolls back
//!
//! Postgres makes DDL transactional, so the whole cycle can be executed
//! against the ordinary test database and then undone. The alternative —
//! a scratch database — would need the entire migration chain replayed into
//! it, because `instance_settings.updated_by` references `users(id)`, and
//! replaying forty migrations to test one is a cost with no matching answer.
//!
//! It takes `test_env::lock()` for the same reason every other test in this
//! feature does: it is holding an exclusive lock on the two tables those tests
//! read and write, and the ledger's own notes record what unserialised
//! settings tests cost once already.

use sqlx::{Connection as _, PgConnection};

use crate::settings::test_env;
use crate::test_support::db_sync;

const UP: &str = include_str!("../../migrations/202609071200000000_instance_settings.up.sql");
const DOWN: &str = include_str!("../../migrations/202609071200000000_instance_settings.down.sql");
/// Later migrations that change these tables, oldest first: undone before
/// `DOWN` and redone after `UP`, so the cycle ends where the chain does. Each
/// one's own down is exercised on the way.
const LATER: &[(&str, &str)] = &[(
    include_str!("../../migrations/202612181100000000_setting_change_sets.up.sql"),
    include_str!("../../migrations/202612181100000000_setting_change_sets.down.sql"),
)];

/// Every column the resolver and the change writer actually read, by table.
/// Named here rather than counted, so a migration that adds a column does not
/// fail this test and a migration that drops one does.
const EXPECTED: &[(&str, &[&str])] = &[
    (
        "instance_settings",
        &[
            "key",
            "value",
            "updated_by",
            "updated_at",
            "created_by",
            "created_at",
        ],
    ),
    (
        "instance_setting_changes",
        &[
            "id",
            "key",
            "previous_value",
            "new_value",
            "redacted",
            "changed_by",
            "changed_at",
            "source",
        ],
    ),
];

async fn columns(conn: &mut PgConnection, table: &str) -> Vec<String> {
    sqlx::query_scalar!(
        r#"SELECT column_name::text AS "name!" FROM information_schema.columns
           WHERE table_schema = 'public' AND table_name = $1 ORDER BY column_name"#,
        table,
    )
    .fetch_all(conn)
    .await
    .expect("read the columns")
}

async fn indexes(conn: &mut PgConnection, table: &str) -> Vec<String> {
    sqlx::query_scalar!(
        r#"SELECT indexname::text AS "name!" FROM pg_indexes
           WHERE schemaname = 'public' AND tablename = $1 ORDER BY indexname"#,
        table,
    )
    .fetch_all(conn)
    .await
    .expect("read the indexes")
}

async fn snapshot(conn: &mut PgConnection) -> Vec<(String, Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    for (table, _) in EXPECTED {
        out.push((
            (*table).to_string(),
            columns(conn, table).await,
            indexes(conn, table).await,
        ));
    }
    out
}

#[test]
fn down_then_up_leaves_the_schema_it_started_with() {
    let _guard = test_env::lock();
    // Every assertion below happens inside this transaction, and the
    // transaction is never committed: dropping it rolls back whatever ran,
    // the DDL included.
    db_sync(|conn| {
        Box::pin(async move {
            let mut tx = conn.begin().await.expect("a transaction");
            let before = snapshot(&mut tx).await;

            // The tables must exist to begin with, or this test would pass
            // trivially against a database where the migration never ran — the
            // "passed by not running" shape the ledger has already paid for once.
            for (table, expected) in EXPECTED {
                let found = columns(&mut tx, table).await;
                assert!(
                    !found.is_empty(),
                    "`{table}` does not exist before the cycle; the test database is not migrated"
                );
                for column in *expected {
                    assert!(
                        found.iter().any(|c| c == column),
                        "`{table}` is missing `{column}` before the cycle"
                    );
                }
            }

            for (_, later_down) in LATER.iter().rev() {
                sqlx::raw_sql(*later_down)
                    .execute(&mut *tx)
                    .await
                    .expect("a later migration's down.sql runs");
            }
            sqlx::raw_sql(DOWN)
                .execute(&mut *tx)
                .await
                .expect("down.sql runs");

            for (table, _) in EXPECTED {
                assert!(
                    columns(&mut tx, table).await.is_empty(),
                    "`{table}` survived down.sql — the next up.sql would fail on an object that already exists"
                );
            }

            sqlx::raw_sql(UP)
                .execute(&mut *tx)
                .await
                .expect("up.sql runs after down.sql");
            for (later_up, _) in LATER {
                sqlx::raw_sql(*later_up)
                    .execute(&mut *tx)
                    .await
                    .expect("a later migration's up.sql runs again");
            }

            assert_eq!(
                snapshot(&mut tx).await,
                before,
                "the schema after down → up is not the schema before it"
            );
        })
    });
}

#[test]
fn down_drops_only_what_up_created() {
    let _guard = test_env::lock();
    db_sync(|conn| {
        Box::pin(async move {
            let mut tx = conn.begin().await.expect("a transaction");
            // `instance_settings.updated_by` references `users`, and
            // `instance_access_settings` is spec 035's table sitting beside these
            // two. A `DROP ... CASCADE` in the wrong place takes one of them, and
            // the symptom would be a downgrade that quietly destroys accounts.
            let neighbours = ["users", "instance_access_settings"];
            let mut before = Vec::new();
            for table in neighbours {
                before.push(columns(&mut tx, table).await);
            }

            sqlx::raw_sql(DOWN)
                .execute(&mut *tx)
                .await
                .expect("down.sql runs");

            for (table, expected) in neighbours.iter().zip(before) {
                assert_eq!(
                    columns(&mut tx, table).await,
                    expected,
                    "down.sql changed `{table}`, which it did not create"
                );
            }
        })
    });
}
