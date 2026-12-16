//! Deleting an account takes its whole library, and nothing of it survives
//! anywhere (spec 049 T089, T090; spec 050 FR-062 to FR-064).
//!
//! Checked by reading the tables afterwards for anything that still names the
//! deleted books, rather than by trusting the cascades the migrations
//! declare: a cascade that was never there is invisible until something
//! looks.

use diesel::PgConnection;
use uuid::Uuid;

use crate::compendium::collections;
use crate::compendium::store::{self, NewBook};
use crate::content::{Entry, NameState, ReadValue};
use crate::library::book_list::switch_on;
use crate::library::deltas::{self, Content};
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::{test_app_state, try_test_connection};

const SYSTEM: &str = "test-system";

fn a_book(conn: &mut PgConnection, owner: Uuid, title: &str) -> store::Compendium {
    store::import_book(
        conn,
        owner,
        NewBook {
            book_title: title.to_string(),
            source_hash: format!("{:0>64}", Uuid::now_v7().simple()),
            system_id: SYSTEM.to_string(),
            parser_version: "reader-test".to_string(),
            page_count: 10,
            silent_page_count: 0,
        },
        &[Entry {
            kind: "creature".to_string(),
            name: "Goblin".to_string(),
            name_state: NameState::Clear,
            page: 3,
            values: [("hits".to_string(), ReadValue::Clear("7".to_string()))]
                .into_iter()
                .collect(),
            text: None,
            suspect: false,
            extras: None,
        }],
    )
    .unwrap()
}

async fn a_world_on_the_system(pg: &sqlx::PgPool, owner: Uuid) -> Uuid {
    let world = insert_test_world(&mut test_db(), owner);
    sqlx::query!(
        "UPDATE worlds SET game_system_id = $1 WHERE id = $2",
        SYSTEM,
        world,
    )
    .execute(pg)
    .await
    .unwrap();
    world
}

/// How many rows anywhere still name one of `books`.
async fn rows_naming(pg: &sqlx::PgPool, books: &[Uuid], titles: &[&str]) -> [i64; 5] {
    let titles: Vec<String> = titles.iter().map(|t| t.to_string()).collect();
    [
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM compendiums WHERE id = ANY($1)"#,
            books,
        )
        .fetch_one(pg)
        .await
        .unwrap(),
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM compendium_entries WHERE compendium_id = ANY($1)"#,
            books,
        )
        .fetch_one(pg)
        .await
        .unwrap(),
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_books WHERE compendium_id = ANY($1)"#,
            books,
        )
        .fetch_one(pg)
        .await
        .unwrap(),
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_entry_deltas
               WHERE compendium_id = ANY($1) OR written_beside_title = ANY($2)"#,
            books,
            &titles,
        )
        .fetch_one(pg)
        .await
        .unwrap(),
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM shelf_collection_versions
               WHERE compendium_id = ANY($1)"#,
            books,
        )
        .fetch_one(pg)
        .await
        .unwrap(),
    ]
}

/// **T089, FR-062, FR-064.** An account with a book no world ever used, a
/// collection, and a book switched on in its world with a change and an
/// addition over it. After the account is deleted, not one row anywhere names
/// any of them — no base, no entry, no link, no delta, no kept addition — and
/// another account's book is exactly where it was.
#[tokio::test]
async fn deleting_an_account_leaves_nothing_of_its_library() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let bystander = insert_test_user(&mut db);
    // The library's own writers are the content area's, on a Diesel
    // connection; the deletion and every read below are sqlx.
    let mut conn = try_test_connection().expect("the test database");

    // Titles unique to this run: the test database is shared, and another
    // test's kept addition beside its own "Monster Manual" is not this one's.
    let run = Uuid::now_v7().simple().to_string();
    let titles = [
        format!("Book Nobody Opened {run}"),
        format!("Monster Manual {run}"),
        format!("Fen Folk {run}"),
    ];
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let unused = a_book(&mut conn, owner, titles[0]);
    let used = a_book(&mut conn, owner, titles[1]);
    let collection = collections::create_collection(&mut conn, owner, titles[2], SYSTEM).unwrap();
    collections::write_entry(
        &mut conn,
        owner,
        collection.id,
        "creature",
        "Mire Hag",
        Content::Prose("Lives in the fen.".to_string()),
    )
    .unwrap();
    let theirs = a_book(&mut conn, bystander, "Their Own Book");

    let world = a_world_on_the_system(&state.pg, owner).await;
    switch_on(&mut conn, owner, world, used.id).unwrap();
    switch_on(&mut conn, owner, world, collection.id).unwrap();
    deltas::change_entry(
        &mut conn,
        owner,
        world,
        used.id,
        "creature",
        "Goblin",
        Content::Fields(
            [("hits".to_string(), ReadValue::Clear("12".to_string()))]
                .into_iter()
                .collect(),
        ),
    )
    .unwrap();
    deltas::add_entry(
        &mut conn,
        owner,
        world,
        used.id,
        "creature",
        "Bog Wight",
        Content::Prose("It was a traveller once.".to_string()),
    )
    .unwrap();

    let books = [unused.id, used.id, collection.id];
    assert_eq!(
        rows_naming(&state.pg, &books, &titles).await,
        [3, 3, 2, 2, 1]
    );

    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    crate::users::delete_user_data_on_pg(&mut pg, owner)
        .await
        .unwrap();

    assert_eq!(
        rows_naming(&state.pg, &books, &titles).await,
        [0, 0, 0, 0, 0],
        "bases, entries, book-list links, deltas and earlier versions: nothing names the deleted library"
    );
    assert_eq!(
        store::entries_for(&mut conn, bystander, theirs.id, None)
            .unwrap()
            .len(),
        1,
        "another account's book is untouched"
    );
}

/// **T090, FR-063.** The world goes with its owner, and the player's character
/// is copied to the player first, as it always was — but nothing of the book
/// the world was running comes with it. The player's shelf is empty, none of
/// their worlds lists the book, and none holds a change over it.
#[tokio::test]
async fn a_rescued_character_brings_no_book_with_it() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let player = insert_test_user(&mut db);
    // The library's own writers and readers are the content area's, on a
    // Diesel connection; the deletion and the other reads are sqlx.
    let mut conn = try_test_connection().expect("the test database");

    let title = format!("Monster Manual {}", Uuid::now_v7().simple());
    let book = a_book(&mut conn, owner, &title);
    let campaign = a_world_on_the_system(&state.pg, owner).await;
    let scene = insert_test_scene(&mut db, campaign, owner);
    insert_test_world_member(&mut db, campaign, player, "Player");
    switch_on(&mut conn, owner, campaign, book.id).unwrap();
    insert_test_actor(&mut db, campaign, scene, player);

    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    crate::users::delete_user_data_on_pg(&mut pg, owner)
        .await
        .unwrap();

    let players_worlds: Vec<Uuid> =
        sqlx::query_scalar!("SELECT id FROM worlds WHERE created_by = $1", player)
            .fetch_all(&mut *pg)
            .await
            .unwrap();
    assert!(
        !players_worlds.is_empty(),
        "the character was rescued into a world of the player's"
    );
    assert!(
        store::library_for(&mut conn, player).unwrap().is_empty(),
        "no book moved to the player's shelf"
    );
    let linked = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM world_books WHERE world_id = ANY($1)"#,
        &players_worlds,
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap();
    let changed = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM world_entry_deltas WHERE world_id = ANY($1)"#,
        &players_worlds,
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap();
    assert_eq!((linked, changed), (0, 0), "and no world of theirs reads it");
    assert_eq!(
        rows_naming(&state.pg, &[book.id], &[title.as_str()]).await,
        [0, 0, 0, 0, 0]
    );
}
