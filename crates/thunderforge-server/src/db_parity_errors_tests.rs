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

use crate::test_support::try_test_connection;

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
    // `helpers::world_write_error`: a second world of the same name.
    ("worlds", "idx_worlds_owner_name_unique"),
    // `mutations_invites`: joining twice.
    ("world_members", "world_members_world_id_user_id_key"),
];

#[test]
fn the_constraints_error_mappers_rely_on_still_exist() {
    let Some(mut conn) = try_test_connection() else {
        return;
    };
    for (table, name) in BRANCHED_ON {
        assert!(
            driver::constraint_or_unique_index_exists(&mut conn, table, name),
            "{table}.{name} is gone; the mapper that names it needs changing"
        );
    }
}

#[test]
fn a_violation_reports_its_kind_and_its_constraint() {
    let Some(mut conn) = try_test_connection() else {
        return;
    };
    let seen = driver::provoke_each(&mut conn);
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

/// The driver-specific half. Diesel today.
mod driver {
    use diesel::connection::SimpleConnection;
    use diesel::prelude::*;
    use diesel::result::{DatabaseErrorKind, Error};
    use diesel::sql_types::{Bool, Integer, Text};

    #[derive(QueryableByName)]
    struct Exists {
        #[diesel(sql_type = Bool)]
        exists: bool,
    }

    pub fn constraint_or_unique_index_exists(
        conn: &mut PgConnection,
        table: &str,
        name: &str,
    ) -> bool {
        diesel::sql_query(
            "SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = $1::regclass AND conname = $2) \
                 OR EXISTS (SELECT 1 FROM pg_indexes WHERE tablename = $1 AND indexname = $2 \
                            AND indexdef LIKE 'CREATE UNIQUE%') AS exists",
        )
        .bind::<Text, _>(table)
        .bind::<Text, _>(name)
        .get_result::<Exists>(conn)
        .expect("lookup")
        .exists
    }

    fn describe(error: Error) -> (String, Option<String>) {
        match error {
            Error::NotFound => ("not_found".to_owned(), None),
            Error::DatabaseError(kind, info) => {
                let kind = match kind {
                    DatabaseErrorKind::UniqueViolation => "unique",
                    DatabaseErrorKind::ForeignKeyViolation => "foreign_key",
                    DatabaseErrorKind::CheckViolation => "check",
                    other => panic!("unexpected kind {other:?}"),
                };
                (kind.to_owned(), info.constraint_name().map(str::to_owned))
            }
            other => panic!("unexpected error {other:?}"),
        }
    }

    /// Temporary tables, in a transaction that is always rolled back.
    pub fn provoke_each(conn: &mut PgConnection) -> Vec<(String, Option<String>)> {
        let mut seen = Vec::new();
        let _ = conn.transaction::<(), Error, _>(|conn| {
            conn.batch_execute(
                "CREATE TEMP TABLE parity_u (id int PRIMARY KEY, name text, n int, \
                   CONSTRAINT parity_u_name UNIQUE (name), CONSTRAINT parity_u_positive CHECK (n > 0)); \
                 CREATE TEMP TABLE parity_child (id int PRIMARY KEY, parent int, \
                   CONSTRAINT parity_child_parent_fkey FOREIGN KEY (parent) REFERENCES parity_u (id)); \
                 INSERT INTO parity_u VALUES (1, 'a', 1)",
            )?;
            for statement in [
                "INSERT INTO parity_u VALUES (2, 'a', 1)",
                "INSERT INTO parity_child VALUES (1, 99)",
                "INSERT INTO parity_u VALUES (3, 'c', 0)",
            ] {
                let err = conn
                    .transaction::<(), Error, _>(|conn| diesel::sql_query(statement).execute(conn).map(|_| ()))
                    .expect_err(statement);
                seen.push(describe(err));
            }
            #[derive(QueryableByName, Debug)]
            #[allow(dead_code)]
            struct Row {
                #[diesel(sql_type = Integer)]
                id: i32,
            }
            let err = diesel::sql_query("SELECT id FROM parity_u WHERE id = 42")
                .get_result::<Row>(conn)
                .expect_err("no row");
            seen.push(describe(err));
            Err(Error::RollbackTransaction)
        });
        seen
    }
}
