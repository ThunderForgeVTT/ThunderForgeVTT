//! The invariant, attempted from outside every route (spec 049 FR-054a,
//! FR-056, ADR-097).
//!
//! Written as raw SQL on purpose, as `store_tests` writes its attempts on
//! origin's immutability: the claim is that a collection cannot contain
//! uploaded content **by any route**, and the only way to find out whether a
//! rule lives in the database or merely in the discipline of today's callers
//! is to go around the callers. These run as the database superuser the test
//! suite connects as, which is also the answer to "can an operator with psql
//! do it?" — no.

use super::*;
use crate::collections::MEMBER_TYPES;
use crate::compendium::store::{NewBook, import_book_pg};
use crate::content::{Entry, NameState};
use crate::test_support::pg::{
    insert_test_ability, insert_test_actor, insert_test_item, insert_test_lore_entry,
    insert_test_scene, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::test_app_state;
use sqlx::PgConnection;

fn a_book(title: &str) -> NewBook {
    NewBook {
        book_title: title.to_string(),
        source_hash: format!("{:0>64}", Uuid::now_v7().simple()),
        system_id: "test-system".to_string(),
        parser_version: "reader-test".to_string(),
        page_count: 1,
        silent_page_count: 0,
    }
}

fn prose(name: &str, text: &str) -> Entry {
    Entry {
        kind: "prose".to_string(),
        name: name.to_string(),
        name_state: NameState::Clear,
        page: 1,
        values: Default::default(),
        text: Some(text.to_string()),
        suspect: false,
        extras: None,
    }
}

/// One book on `owner`'s shelf, and the id of the single entry in it.
async fn an_uploaded_entry_pg(conn: &mut PgConnection, owner: Uuid, entry: Entry) -> (Uuid, Uuid) {
    let book = import_book_pg(conn, owner, a_book("Monster Manual"), &[entry])
        .await
        .expect("import");
    let entry_id = entry_of(conn, book.id).await;
    (book.id, entry_id)
}

async fn entry_of(conn: &mut PgConnection, book: Uuid) -> Uuid {
    sqlx::query_scalar!(
        "SELECT id FROM compendium_entries WHERE compendium_id = $1 LIMIT 1",
        book
    )
    .fetch_one(&mut *conn)
    .await
    .expect("the entry was stored")
}

async fn a_collection_pg(conn: &mut PgConnection, world: Uuid, owner: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_collections (id, world_id, name, created_by, updated_by)
         VALUES ($1, $2, 'A haunted manor', $3, $3)",
        id,
        world,
        owner,
    )
    .execute(&mut *conn)
    .await
    .expect("collection");
    id
}

/// The raw write a route would make, with nothing in front of it.
async fn put_in_collection_pg(
    conn: &mut PgConnection,
    collection: Uuid,
    member_type: &str,
    member_id: Uuid,
    added_by: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_collection_members (id, collection_id, member_type, member_id, added_by)
         VALUES ($1, $2, $3, $4, $5)",
        Uuid::now_v7(),
        collection,
        member_type,
        member_id,
        added_by,
    )
    .execute(&mut *conn)
    .await
    .map(|done| done.rows_affected())
}

async fn members_of_pg(conn: &mut PgConnection, collection: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM world_collection_members WHERE collection_id = $1"#,
        collection
    )
    .fetch_one(&mut *conn)
    .await
    .expect("count")
}

/// FR-054a: the write itself is refused — not a route, not a resolver, the
/// INSERT — and it is refused as an origin refusal a route can phrase.
#[tokio::test]
async fn a_collection_cannot_be_given_uploaded_content_even_by_raw_sql() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let collection = a_collection_pg(&mut conn, world, owner).await;
    let (_, entry) =
        an_uploaded_entry_pg(&mut conn, owner, prose("Goblin", "Small and cruel.")).await;

    let refused = put_in_collection_pg(
        &mut conn,
        collection,
        content_type::COMPENDIUM_ENTRY,
        entry,
        owner,
    )
    .await
    .expect_err("the database must refuse uploaded content into a collection");

    assert_eq!(
        refusal_from_database_pg(&refused),
        Some(LeaveRefusal::Uploaded),
        "the refusal must be recognisable as origin, got: {refused}"
    );
    assert_eq!(members_of_pg(&mut conn, collection).await, 0);
}

/// The rule restricts an origin, not a subject. The same collection, the same
/// raw write, and authored content goes straight in.
#[tokio::test]
async fn authored_content_enters_a_collection_through_the_same_write() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let collection = a_collection_pg(&mut conn, world, owner).await;
    let item = insert_test_item(&mut test_db(), world, owner);

    put_in_collection_pg(&mut conn, collection, "item", item, owner)
        .await
        .expect("authored content must be accepted");
    assert_eq!(members_of_pg(&mut conn, collection).await, 1);
}

/// The other way in: an existing, legitimate membership row rewritten to point
/// at uploaded content. A guard on INSERT alone would be a guard with a door
/// beside it.
#[tokio::test]
async fn a_membership_cannot_be_repointed_at_uploaded_content() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let collection = a_collection_pg(&mut conn, world, owner).await;
    let item = insert_test_item(&mut test_db(), world, owner);
    put_in_collection_pg(&mut conn, collection, "item", item, owner)
        .await
        .expect("authored");
    let (_, entry) =
        an_uploaded_entry_pg(&mut conn, owner, prose("Goblin", "Small and cruel.")).await;

    let refused = sqlx::query!(
        "UPDATE world_collection_members
            SET member_type = 'compendium_entry', member_id = $1
          WHERE collection_id = $2",
        entry,
        collection,
    )
    .execute(&mut *conn)
    .await
    .expect_err("repointing a member at uploaded content must be refused");
    assert_eq!(
        refusal_from_database_pg(&refused),
        Some(LeaveRefusal::Uploaded)
    );
}

/// An origin nobody has established is refused, not waved through: a typo in
/// a member type, a type added next year without an arm, and an id that
/// resolves to nothing all fail closed.
#[tokio::test]
async fn content_of_unknown_origin_is_refused_rather_than_presumed_authored() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let collection = a_collection_pg(&mut conn, world, owner).await;
    let item = insert_test_item(&mut test_db(), world, owner);

    for (member_type, member_id) in [("spaceship", item), ("item", Uuid::now_v7())] {
        let refused = put_in_collection_pg(&mut conn, collection, member_type, member_id, owner)
            .await
            .expect_err("an unestablished origin must be refused");
        assert_eq!(
            refusal_from_database_pg(&refused),
            Some(LeaveRefusal::NotEstablished),
            "{member_type}: {refused}"
        );
    }
    assert_eq!(members_of_pg(&mut conn, collection).await, 0);
}

/// Spec 026 keeps a membership row after its artifact is deleted, so the
/// collection stays openable. The guard must not turn that into a collection
/// that can no longer be reordered — it asks about *what* a row carries, and
/// a reorder does not change that.
#[tokio::test]
async fn a_collection_whose_member_was_deleted_can_still_be_reordered() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let collection = a_collection_pg(&mut conn, world, owner).await;
    let item = insert_test_item(&mut test_db(), world, owner);
    put_in_collection_pg(&mut conn, collection, "item", item, owner)
        .await
        .expect("authored");

    sqlx::query!("DELETE FROM world_items WHERE id = $1", item)
        .execute(&mut *conn)
        .await
        .expect("delete the artifact");

    sqlx::query!(
        "UPDATE world_collection_members SET sort_order = 7 WHERE collection_id = $1",
        collection
    )
    .execute(&mut *conn)
    .await
    .expect("a reorder must not be refused for content that is merely gone");
}

/// The lookup answers per entry and for every member type a collection may
/// hold. Walks `MEMBER_TYPES` rather than a hand-written list, so a sixth type
/// added there without an arm in the SQL function fails here instead of being
/// refused in production with a message nobody can explain.
#[tokio::test]
async fn every_kind_of_content_answers_for_its_own_origin() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let scene = insert_test_scene(&mut test_db(), world, owner);

    let authored = [
        (
            "actor",
            insert_test_actor(&mut test_db(), world, scene, owner),
        ),
        ("item", insert_test_item(&mut test_db(), world, owner)),
        ("ability", insert_test_ability(&mut test_db(), world, owner)),
        ("lore", insert_test_lore_entry(&mut test_db(), world, owner)),
        ("scene", scene),
    ];
    for member_type in MEMBER_TYPES {
        let (_, id) = authored
            .iter()
            .find(|(kind, _)| kind == member_type)
            .unwrap_or_else(|| panic!("no fixture for member type {member_type}"));
        assert_eq!(
            origin_of_pg(&mut conn, member_type, *id).await.unwrap(),
            Some(ContentOrigin::Authored),
            "{member_type}"
        );
    }

    let (book, entry) =
        an_uploaded_entry_pg(&mut conn, owner, prose("Goblin", "Small and cruel.")).await;
    assert_eq!(
        origin_of_pg(&mut conn, content_type::COMPENDIUM_ENTRY, entry)
            .await
            .unwrap(),
        Some(ContentOrigin::Uploaded)
    );
    assert_eq!(
        origin_of_pg(&mut conn, content_type::COMPENDIUM, book)
            .await
            .unwrap(),
        Some(ContentOrigin::Uploaded)
    );

    assert_eq!(
        origin_of_pg(&mut conn, "item", Uuid::now_v7())
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        origin_of_pg(&mut conn, "spaceship", entry).await.unwrap(),
        None
    );
}

/// FR-056, T054: the licence of the uploaded document makes no difference.
///
/// The book here says, in every place a licence could be said — its title and
/// its own text — that it is openly licensed. It is still uploaded, and still
/// cannot enter a collection. There is nothing to configure to make it
/// otherwise: `NewBook` has no licence field and the guard reads none, which
/// is the point of deciding by origin (049 decision 4). The known cost this
/// accepts is recorded in FR-056a, and the refusal names the two routes left.
#[tokio::test]
async fn an_openly_licensed_book_is_still_uploaded_and_still_cannot_leave() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let collection = a_collection_pg(&mut conn, world, owner).await;

    let book = import_book_pg(
        &mut conn,
        owner,
        a_book("System Reference Document 5.1 (CC-BY-4.0)"),
        &[prose(
            "Legal Information",
            "This work is licensed under the Creative Commons Attribution 4.0 \
             International License. You are free to share and adapt it.",
        )],
    )
    .await
    .expect("import");
    assert_eq!(book.origin, ContentOrigin::Uploaded);

    let entry = entry_of(&mut conn, book.id).await;

    let refused = put_in_collection_pg(
        &mut conn,
        collection,
        content_type::COMPENDIUM_ENTRY,
        entry,
        owner,
    )
    .await
    .expect_err("a permissive licence must not open the door");
    let refusal = refusal_from_database_pg(&refused).expect("an origin refusal");
    assert_eq!(refusal, LeaveRefusal::Uploaded);
    assert!(refusal.message().contains("author it"));
    assert!(refusal.message().contains("system pack"));
    assert!(
        !refusal.message().to_lowercase().contains("licen"),
        "the refusal must not suggest a licence was weighed, got: {}",
        refusal.message()
    );
}

/// Every table a route writes to carry content outward has the guard on it.
///
/// Asked of the catalogue rather than by attempting an uploaded share link,
/// because those three tables' foreign keys already make uploaded content
/// unnameable in them today — the guard there is for the day a world artifact
/// can be uploaded, and this is what fails if somebody drops it before then.
#[tokio::test]
async fn every_table_that_carries_content_outward_is_guarded() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let guarded: Vec<String> = sqlx::query_scalar!(
        r#"SELECT c.relname::TEXT AS "table_name!"
           FROM pg_trigger t
           JOIN pg_class c ON c.oid = t.tgrelid
           JOIN pg_proc p ON p.oid = t.tgfoid
          WHERE p.proname = 'refuse_content_that_may_not_leave'
            AND NOT t.tgisinternal
            AND t.tgenabled <> 'D'
          ORDER BY 1"#
    )
    .fetch_all(&mut *conn)
    .await
    .expect("catalogue");

    assert_eq!(
        guarded,
        [
            "world_ability_shares",
            "world_actor_shares",
            "world_collection_members",
            "world_item_shares",
        ]
    );
}

// ---------------------------------------------------------------------------
// Spec 048 FR-033a-d: actors, items and abilities carry their own origin.
// ---------------------------------------------------------------------------

/// `table` is one of the three tables that carry an origin; each has its own
/// statement, so no name is spliced into SQL.
async fn set_origin_pg(
    conn: &mut PgConnection,
    table: &str,
    id: Uuid,
    origin: &str,
) -> Result<u64, sqlx::Error> {
    let origin = match origin {
        "Uploaded" => ContentOrigin::Uploaded,
        "Authored" => ContentOrigin::Authored,
        other => panic!("no origin {other}"),
    };
    let done = match table {
        "world_items" => {
            sqlx::query!(
                "UPDATE world_items SET origin = $2 WHERE id = $1",
                id,
                origin as ContentOrigin
            )
            .execute(&mut *conn)
            .await
        }
        "world_abilities" => {
            sqlx::query!(
                "UPDATE world_abilities SET origin = $2 WHERE id = $1",
                id,
                origin as ContentOrigin
            )
            .execute(&mut *conn)
            .await
        }
        "world_actors" => {
            sqlx::query!(
                "UPDATE world_actors SET origin = $2 WHERE id = $1",
                id,
                origin as ContentOrigin
            )
            .execute(&mut *conn)
            .await
        }
        other => panic!("no origin column on {other}"),
    }?;
    Ok(done.rows_affected())
}

/// FR-033b: an item or an ability is written with its origin, and that is
/// the origin it keeps. Neither direction is allowed.
#[tokio::test]
async fn an_item_or_ability_origin_cannot_change() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let item = insert_test_item(&mut test_db(), world, owner);
    let ability = insert_test_ability(&mut test_db(), world, owner);

    for (table, id) in [("world_items", item), ("world_abilities", ability)] {
        let refused = set_origin_pg(&mut conn, table, id, "Uploaded")
            .await
            .expect_err("an item or ability origin is immutable");
        assert!(
            refused.to_string().contains("origin is immutable"),
            "{table}: {refused}"
        );
    }
    // Writing the same origin back is not a change.
    set_origin_pg(&mut conn, "world_items", item, "Authored")
        .await
        .expect("no change");
}

/// FR-033c: an applied import makes an authored actor uploaded. Nothing makes
/// an uploaded actor authored again, not even a rollback.
#[tokio::test]
async fn an_actor_becomes_uploaded_and_never_goes_back() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let scene = insert_test_scene(&mut test_db(), world, owner);
    let actor = insert_test_actor(&mut test_db(), world, scene, owner);

    set_origin_pg(&mut conn, "world_actors", actor, "Uploaded")
        .await
        .expect("Authored to Uploaded");
    assert_eq!(
        origin_of_pg(&mut conn, "actor", actor).await.unwrap(),
        Some(ContentOrigin::Uploaded)
    );
    let refused = set_origin_pg(&mut conn, "world_actors", actor, "Authored")
        .await
        .expect_err("an uploaded actor stays uploaded");
    assert!(
        refused.to_string().contains("may only become Uploaded"),
        "{refused}"
    );
    assert_eq!(
        origin_of_pg(&mut conn, "actor", actor).await.unwrap(),
        Some(ContentOrigin::Uploaded)
    );
}

/// FR-033d: there is no permissive default. A writer that does not say where
/// its content came from is refused.
#[tokio::test]
async fn an_insert_without_an_origin_fails() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let scene = insert_test_scene(&mut test_db(), world, owner);

    let refusals = [
        sqlx::query!(
            "INSERT INTO world_items (id, world_id, name, created_by)
             VALUES ($1, $2, 'No origin', $3)",
            Uuid::now_v7(),
            world,
            owner,
        )
        .execute(&mut *conn)
        .await
        .map(|_| "world_items"),
        sqlx::query!(
            "INSERT INTO world_abilities (world_id, name, classification, created_by, updated_by)
             VALUES ($1, 'No origin', 'spell', $2, $2)",
            world,
            owner,
        )
        .execute(&mut *conn)
        .await
        .map(|_| "world_abilities"),
        sqlx::query!(
            "INSERT INTO world_actors (id, world_id, scene_id, actor_type, game_system_id, label,
                                       created_by, owned_by, is_public, is_npc)
             VALUES ($1, $2, $3, 'npc', 'dnd5e', 'No origin', $4, $4, false, true)",
            Uuid::now_v7(),
            world,
            scene,
            owner,
        )
        .execute(&mut *conn)
        .await
        .map(|_| "world_actors"),
    ];
    for attempt in refusals {
        let refused = attempt.expect_err("an insert with no origin must fail");
        assert!(refused.to_string().contains("origin"), "{refused}");
    }
}

/// FR-033a: `content_origin()` reads the column, so an uploaded actor, item
/// or ability is refused a collection exactly as an uploaded entry is.
#[tokio::test]
async fn content_origin_reads_the_column_for_actors_items_and_abilities() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = insert_test_world(&mut test_db(), owner);
    let item = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_items (id, world_id, name, created_by, origin)
         VALUES ($1, $2, 'Read from a sheet', $3, 'Uploaded')",
        item,
        world,
        owner,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    let ability = sqlx::query_scalar!(
        "INSERT INTO world_abilities (world_id, name, classification, created_by, updated_by,
                                      origin)
         VALUES ($1, 'Read from a sheet', 'spell', $2, $2, 'Uploaded')
         RETURNING id",
        world,
        owner,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let scene = insert_test_scene(&mut test_db(), world, owner);
    let actor = insert_test_actor(&mut test_db(), world, scene, owner);
    set_origin_pg(&mut conn, "world_actors", actor, "Uploaded")
        .await
        .unwrap();

    for (kind, id) in [("item", item), ("ability", ability), ("actor", actor)] {
        assert_eq!(
            origin_of_pg(&mut conn, kind, id).await.unwrap(),
            Some(ContentOrigin::Uploaded),
            "{kind}"
        );
    }
    let collection = a_collection_pg(&mut conn, world, owner).await;
    let refused = put_in_collection_pg(&mut conn, collection, "item", item, owner)
        .await
        .expect_err("an uploaded item cannot enter a collection");
    assert_eq!(
        refusal_from_database_pg(&refused),
        Some(LeaveRefusal::Uploaded)
    );
}
