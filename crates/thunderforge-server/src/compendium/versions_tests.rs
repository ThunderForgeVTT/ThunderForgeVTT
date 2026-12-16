//! A collection's earlier versions, against a real database (spec 049 T096,
//! spec 050 FR-104, ADR-098).

use super::*;
use crate::compendium::collections::{create_collection_pg, remove_entry_pg, write_entry_pg};
use crate::compendium::store::{self, NewBook};
use crate::content::{Entry, NameState, ReadValue};
use crate::library::deltas::Content;
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;
use sqlx::PgConnection;

const SYSTEM: &str = "test-system";

fn armour(value: &str) -> Content {
    Content::Fields(
        [("armour".to_string(), ReadValue::Clear(value.to_string()))]
            .into_iter()
            .collect(),
    )
}

fn names(entries: &[VersionEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

async fn version_of_pg(conn: &mut PgConnection, id: Uuid) -> i32 {
    sqlx::query_scalar!("SELECT base_version FROM compendiums WHERE id = $1", id)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

/// **FR-104.** Every write and removal keeps the version it replaced, and a
/// restore is a new version, so it can be regretted too.
#[tokio::test]
async fn every_change_keeps_the_version_it_replaced_and_a_restore_is_one_more() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let collection = create_collection_pg(&mut conn, owner, "Fen Folk", SYSTEM)
        .await
        .unwrap();

    write_entry_pg(
        &mut conn,
        owner,
        collection.id,
        "creature",
        "Mire Hag",
        armour("17"),
    )
    .await
    .unwrap();
    let eel = write_entry_pg(
        &mut conn,
        owner,
        collection.id,
        "creature",
        "Bog Eel",
        armour("12"),
    )
    .await
    .unwrap();
    remove_entry_pg(&mut conn, owner, collection.id, eel.id)
        .await
        .unwrap();
    assert_eq!(version_of_pg(&mut conn, collection.id).await, 4);

    let history = history_pg(&mut conn, owner, collection.id).await.unwrap();
    let described: Vec<(i32, &str)> = history
        .iter()
        .map(|past| (past.version, past.replaced_by.as_str()))
        .collect();
    assert_eq!(
        described,
        vec![
            (3, "Took out creature \"Bog Eel\""),
            (2, "Wrote creature \"Bog Eel\""),
            (1, "Wrote creature \"Mire Hag\""),
        ]
    );
    assert_eq!(history[0].entry_total, 2);

    assert!(
        read_at_pg(&mut conn, owner, collection.id, At::Version(1))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        names(
            &read_at_pg(&mut conn, owner, collection.id, At::Version(3))
                .await
                .unwrap()
        ),
        vec!["Bog Eel", "Mire Hag"]
    );
    assert_eq!(
        names(
            &read_at_pg(&mut conn, owner, collection.id, At::Current)
                .await
                .unwrap()
        ),
        vec!["Mire Hag"]
    );

    let restored = restore_pg(&mut conn, owner, collection.id, 3)
        .await
        .unwrap();
    assert_eq!(restored.base_version, 5, "a restore moves on, never back");
    assert_eq!(restored.entry_counts, serde_json::json!({ "creature": 2 }));
    let current = read_at_pg(&mut conn, owner, collection.id, At::Current)
        .await
        .unwrap();
    assert_eq!(names(&current), vec!["Bog Eel", "Mire Hag"]);
    assert_eq!(
        current[0].field_values,
        read_at_pg(&mut conn, owner, collection.id, At::Version(3))
            .await
            .unwrap()[0]
            .field_values
    );

    // The restore is regrettable: what it replaced is version 4, kept.
    let latest = &history_of_pg(&mut conn, owner, collection.id).await[0];
    assert_eq!(
        (latest.version, latest.replaced_by.as_str()),
        (4, "Went back to version 3")
    );
    restore_pg(&mut conn, owner, collection.id, 4)
        .await
        .unwrap();
    assert_eq!(
        names(
            &read_at_pg(&mut conn, owner, collection.id, At::Current)
                .await
                .unwrap()
        ),
        vec!["Mire Hag"]
    );

    assert!(matches!(
        restore_pg(&mut conn, owner, collection.id, 99).await,
        Err(CollectionError::NoSuchVersion { version: 99 })
    ));
}

async fn history_of_pg(conn: &mut PgConnection, owner: Uuid, id: Uuid) -> Vec<PastVersion> {
    history_pg(conn, owner, id).await.unwrap()
}

/// **ADR-098 condition 1.** Nobody but the owner lists, reads or restores an
/// earlier version, and a refused restore changes nothing.
#[tokio::test]
async fn only_the_owner_reaches_an_earlier_version() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let stranger = insert_test_user(&mut test_db());
    let collection = create_collection_pg(&mut conn, owner, "Fen Folk", SYSTEM)
        .await
        .unwrap();
    write_entry_pg(
        &mut conn,
        owner,
        collection.id,
        "creature",
        "Mire Hag",
        armour("17"),
    )
    .await
    .unwrap();

    assert!(matches!(
        history_pg(&mut conn, stranger, collection.id).await,
        Err(CollectionError::NotYours(_))
    ));
    for at in [At::Current, At::Version(1)] {
        assert!(matches!(
            read_at_pg(&mut conn, stranger, collection.id, at).await,
            Err(CollectionError::NotYours(_))
        ));
    }
    assert!(matches!(
        restore_pg(&mut conn, stranger, collection.id, 1).await,
        Err(CollectionError::NotYours(_))
    ));
    assert_eq!(version_of_pg(&mut conn, collection.id).await, 2);
    assert_eq!(
        history_of_pg(&mut conn, owner, collection.id).await.len(),
        1
    );
}

/// **FR-101.** An imported book has no earlier versions, and the database
/// refuses one however it is asked — which is what stops a sync back into a
/// book from any route, since a sync back writes its version first.
#[tokio::test]
async fn the_database_refuses_a_version_of_an_imported_book() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let book = store::import_book_pg(
        &mut conn,
        owner,
        NewBook {
            book_title: "Monster Manual".to_string(),
            source_hash: format!("{:0>64}", Uuid::now_v7().simple()),
            system_id: SYSTEM.to_string(),
            parser_version: "reader-test".to_string(),
            page_count: 320,
            silent_page_count: 0,
        },
        &[Entry {
            kind: "creature".to_string(),
            name: "Goblin".to_string(),
            name_state: NameState::Clear,
            page: 166,
            values: Default::default(),
            text: None,
            suspect: false,
            extras: None,
        }],
    )
    .await
    .unwrap();

    let refused = record_pg(&mut conn, book.id, "Synced from anywhere")
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("FR-101"),
        "refused by the trigger, not by chance: {refused}"
    );

    let raw = sqlx::query!(
        "INSERT INTO shelf_collection_versions (id, compendium_id, version, book_title, entries,
                                                entry_counts, replaced_by)
         VALUES ($1, $2, 1, 'x', '[]', '{}', 'x')",
        Uuid::now_v7(),
        book.id
    )
    .execute(&mut *conn)
    .await;
    assert!(raw.is_err(), "raw SQL is refused as well");

    assert!(history_of_pg(&mut conn, owner, book.id).await.is_empty());
    assert!(matches!(
        restore_pg(&mut conn, owner, book.id, 1).await,
        Err(CollectionError::NoSuchVersion { version: 1 })
    ));
}

/// **ADR-098 condition 3, pinned.** An earlier version's entries are read in
/// one place, [`read_at`], so a moderation check put there withholds content
/// from every version at once. This fails the day a second read appears —
/// through Diesel or through SQL — so that read is looked at rather than
/// slipping past the condition.
#[tokio::test]
async fn an_earlier_version_is_read_in_one_function() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![root.clone()];
    let mut readers = Vec::new();
    while let Some(dir) = stack.pop() {
        for item in std::fs::read_dir(&dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let file = path.file_name().unwrap().to_string_lossy().to_string();
            if !file.ends_with(".rs") || file.ends_with("tests.rs") || file == "schema.rs" {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let shown = path.strip_prefix(&root).unwrap().display().to_string();
            if source.contains("shelf_collection_versions::entries") {
                readers.push(format!("{shown} (entries)"));
            }
            if source
                .to_lowercase()
                .contains("from shelf_collection_versions")
            {
                readers.push(format!("{shown} (SQL)"));
            }
        }
    }
    readers.sort();
    // `record` writes the column; `read_at` is the only read of it. Spec 109:
    // until T035 the module holds both drivers, so the sqlx twins' SQL reads
    // of the table are here too, and pinned below to `read_at_pg` (the one
    // that reads `entries`) and `history_pg` (which does not).
    assert_eq!(
        readers,
        vec![
            "compendium/versions.rs (SQL)".to_string(),
            "compendium/versions.rs (entries)".to_string(),
        ]
    );

    let versions = std::fs::read_to_string(root.join("compendium/versions.rs")).unwrap();
    let uses: Vec<usize> = versions
        .match_indices("shelf_collection_versions::entries")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(
        uses.len(),
        2,
        "one write in `record`, one read in `read_at`"
    );
    let read_at_begins = versions.find("pub fn read_at(").unwrap();
    let read_at_ends = read_at_begins + versions[read_at_begins..].find("\n}\n").unwrap();
    let record_begins = versions.find("pub(crate) fn record(").unwrap();
    assert!(
        uses[0] > record_begins && uses[0] < read_at_begins,
        "the write is in `record`"
    );
    assert!(
        (read_at_begins..read_at_ends).contains(&uses[1]),
        "the read is in `read_at`"
    );

    // The same, through sqlx: every SQL read of the table is in one of two
    // functions, and only `read_at_pg`'s names `entries`.
    let lower = versions.to_lowercase();
    let reads: Vec<usize> = lower
        .match_indices("from shelf_collection_versions")
        .map(|(at, _)| at)
        .collect();
    let span = |name: &str| {
        let begins = versions.find(name).unwrap();
        begins..begins + versions[begins..].find("\n}\n").unwrap()
    };
    let (read_at_pg, history_pg) = (
        span("pub async fn read_at_pg("),
        span("pub async fn history_pg("),
    );
    assert_eq!(reads.len(), 2, "one SQL read in each of the two");
    for at in reads {
        let select = lower[..at].rfind("select").unwrap();
        let names_entries = lower[select..at]
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|word| word == "entries");
        if read_at_pg.contains(&at) {
            assert!(names_entries, "`read_at_pg` reads the entries");
        } else {
            assert!(history_pg.contains(&at), "a SQL read outside the two");
            assert!(!names_entries, "`history_pg` names versions, not entries");
        }
    }
}
