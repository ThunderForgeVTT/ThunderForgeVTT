//! Spec 109 (T004, research R9): what the error mappers read from a failed
//! write, pinned before the driver changes.
//!
//! The user-visible sentences live at their call sites and their own tests
//! (inventory: `specs/109-sqlx-cutover/error-sites.md`). What every mapper
//! depends on is narrower, and it is what a new driver could silently get
//! wrong: that a unique, foreign-key or check violation is reported as that
//! kind, with the violated constraint's name, and that "no row" is its own
//! error. These tests pin that, plus the constraint names the mappers branch
//! on, so the cutover has to keep both.
//!
//! As in `db_parity_tests`, only `driver` below knows which driver it is.

use crate::test_support::{db_sync, try_test_database_url};

/// Constraints an error mapper names or branches on, by table.
const BRANCHED_ON: &[(&str, &str)] = &[
    // `mutations_lore_sync::insert_connection` branches on `contains("world")`.
    // Both names contain it, so the "directory claimed" sentence is
    // unreachable today (error-sites.md, finding 1). Pinned as it is: the
    // cutover keeps behaviour, the fix is its own change.
    (
        "lore_repository_connections",
        "lore_repository_connections_world_id_key",
    ),
    (
        "lore_repository_connections",
        "lore_repository_connections_one_world_per_directory",
    ),
    // `mutations_compendium`: re-importing the same file.
    ("compendiums", "compendiums_owner_source_hash_unique"),
    // `helpers::world_write_error_pg`: a second world of the same name.
    ("worlds", "idx_worlds_owner_name_unique"),
    // `mutations_invites`: joining twice.
    ("world_members", "world_members_world_id_user_id_key"),
];

#[test]
fn the_constraints_error_mappers_rely_on_still_exist() {
    if try_test_database_url().is_none() {
        return;
    }
    for (table, name) in BRANCHED_ON {
        assert!(
            driver::constraint_or_unique_index_exists(table, name),
            "{table}.{name} is gone; the mapper that names it needs changing"
        );
    }
}

#[test]
fn a_violation_reports_its_kind_and_its_constraint() {
    if try_test_database_url().is_none() {
        return;
    }
    let seen = driver::provoke_each();
    assert_eq!(
        seen,
        vec![
            ("unique".to_owned(), Some("parity_u_name".to_owned())),
            (
                "foreign_key".to_owned(),
                Some("parity_child_parent_fkey".to_owned())
            ),
            ("check".to_owned(), Some("parity_u_positive".to_owned())),
            ("not_found".to_owned(), None),
        ]
    );
}

/// The driver-specific half: sqlx, classified by `db::Failure` as every
/// mapper classifies it.
mod driver {
    use super::db_sync;
    use crate::db::Failure;
    use sqlx::Connection as _;

    pub fn constraint_or_unique_index_exists(table: &str, name: &str) -> bool {
        let (table, name) = (table.to_owned(), name.to_owned());
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = $1::regclass AND conname = $2) \
                         OR EXISTS (SELECT 1 FROM pg_indexes WHERE tablename = $1 AND indexname = $2 \
                                    AND indexdef LIKE 'CREATE UNIQUE%')",
                )
                .bind(table)
                .bind(name)
                .fetch_one(c)
                .await
                .expect("lookup")
            })
        })
    }

    fn describe(error: &sqlx::Error) -> (String, Option<String>) {
        match Failure::of(error) {
            Failure::NotFound => ("not_found".to_owned(), None),
            Failure::Unique(c) => ("unique".to_owned(), c),
            Failure::ForeignKey(c) => ("foreign_key".to_owned(), c),
            Failure::Check(c) => ("check".to_owned(), c),
            Failure::Other => panic!("unexpected error {error:?}"),
        }
    }

    /// Temporary tables, in a transaction that is always rolled back.
    pub fn provoke_each() -> Vec<(String, Option<String>)> {
        db_sync(|c| {
            Box::pin(async move {
                let mut seen = Vec::new();
                let mut tx = c.begin().await.expect("begin");
                sqlx::raw_sql(
                    "CREATE TEMP TABLE parity_u (id int PRIMARY KEY, name text, n int, \
                       CONSTRAINT parity_u_name UNIQUE (name), CONSTRAINT parity_u_positive CHECK (n > 0)); \
                     CREATE TEMP TABLE parity_child (id int PRIMARY KEY, parent int, \
                       CONSTRAINT parity_child_parent_fkey FOREIGN KEY (parent) REFERENCES parity_u (id)); \
                     INSERT INTO parity_u VALUES (1, 'a', 1)",
                )
                .execute(&mut *tx)
                .await
                .expect("setup");
                for statement in [
                    "INSERT INTO parity_u VALUES (2, 'a', 1)",
                    "INSERT INTO parity_child VALUES (1, 99)",
                    "INSERT INTO parity_u VALUES (3, 'c', 0)",
                ] {
                    let mut savepoint = tx.begin().await.expect("savepoint");
                    let err = sqlx::query(statement)
                        .execute(&mut *savepoint)
                        .await
                        .expect_err(statement);
                    savepoint.rollback().await.expect("rollback to savepoint");
                    seen.push(describe(&err));
                }
                let err = sqlx::query_scalar::<_, i32>("SELECT id FROM parity_u WHERE id = 42")
                    .fetch_one(&mut *tx)
                    .await
                    .expect_err("no row");
                seen.push(describe(&err));
                tx.rollback().await.expect("rollback");
                seen
            })
        })
    }
}
