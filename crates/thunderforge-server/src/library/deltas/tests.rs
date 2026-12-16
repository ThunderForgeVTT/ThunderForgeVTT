//! A world's changes over its books, first as a pure rule and then against a
//! real database (spec 050 T071 to T075).
//!
//! The pure tests pin what a world reads. The database tests attack the same
//! rules from outside this module — raw SQL against the table, a second world,
//! the base's own rows — because a rule that holds only while this module is
//! the caller is a rule until somebody writes a different caller.

use super::*;
use crate::compendium::store::{self, NewBook};
use crate::content::{Entry, NameState};
use crate::library::book_list::switch_on_pg;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

pub(super) const SYSTEM: &str = "test-system";

pub(super) fn a_book(title: &str) -> NewBook {
    NewBook {
        book_title: title.to_string(),
        source_hash: format!("{:0>64}", Uuid::now_v7().simple()),
        system_id: SYSTEM.to_string(),
        parser_version: "reader-test".to_string(),
        page_count: 320,
        silent_page_count: 0,
    }
}

pub(super) fn clear(value: &str) -> ReadValue {
    ReadValue::Clear(value.to_string())
}

pub(super) fn a_creature(name: &str, armour: &str, page: u32) -> Entry {
    Entry {
        kind: "creature".to_string(),
        name: name.to_string(),
        name_state: NameState::Clear,
        page,
        values: [
            ("armour".to_string(), clear(armour)),
            ("hits".to_string(), clear("7")),
            ("speed".to_string(), ReadValue::Unread),
        ]
        .into_iter()
        .collect(),
        text: None,
        suspect: false,
        extras: None,
    }
}

fn a_feat(name: &str, text: &str) -> Entry {
    Entry {
        kind: "feat".to_string(),
        name: name.to_string(),
        name_state: NameState::Clear,
        page: 165,
        values: Default::default(),
        text: Some(text.to_string()),
        suspect: false,
        extras: None,
    }
}

pub(super) fn fields(pairs: &[(&str, ReadValue)]) -> Content {
    Content::Fields(
        pairs
            .iter()
            .map(|(field, value)| (field.to_string(), value.clone()))
            .collect(),
    )
}

pub(super) struct Table {
    pub(super) owner: Uuid,
    pub(super) world: Uuid,
    pub(super) book: store::Compendium,
}

pub(super) async fn a_world_running(conn: &mut PgConnection, owner: Uuid) -> Uuid {
    let world_id = insert_test_world(&mut test_db(), owner);
    sqlx::query!(
        "UPDATE worlds SET game_system_id = $2 WHERE id = $1",
        world_id,
        SYSTEM
    )
    .execute(&mut *conn)
    .await
    .expect("failed to set the world's system");
    world_id
}

/// A raw SQL literal as the tests below write one (`NULL`, or a quoted
/// string), as the value it stands for.
pub(super) fn literal(sql: &str) -> Option<String> {
    (sql != "NULL").then(|| sql.trim_matches('\'').to_string())
}

/// An owner, a world running a book with a goblin, an orc and a feat.
pub(super) async fn a_table(conn: &mut PgConnection) -> Table {
    let owner = insert_test_user(&mut test_db());
    let world = a_world_running(conn, owner).await;
    let book = store::import_book_pg(
        conn,
        owner,
        a_book("Monster Manual"),
        &[
            a_creature("Goblin", "15", 166),
            a_creature("Orc", "13", 246),
            a_feat("Alert", "You gain a +5 bonus to initiative."),
        ],
    )
    .await
    .unwrap();
    switch_on_pg(conn, owner, world, book.id).await.unwrap();
    Table { owner, world, book }
}

/// Every stored byte of a book's entries, in a stable order: what "the base
/// is untouched" means, checked rather than assumed.
pub(super) async fn base_bytes(
    conn: &mut PgConnection,
    compendium_id: Uuid,
) -> Vec<(String, String, String)> {
    sqlx::query!(
        "SELECT id, name, field_values, prose_text FROM compendium_entries
         WHERE compendium_id = $1 ORDER BY kind, name",
        compendium_id
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|row| {
        (
            format!("{}/{}", row.id, row.name),
            row.field_values.to_string(),
            row.prose_text.unwrap_or_default(),
        )
    })
    .collect()
}

pub(super) async fn read(conn: &mut PgConnection, world: Uuid, book: Uuid) -> Resolution {
    world_reads_pg(conn, world, book, None, false)
        .await
        .unwrap()
        .1
}

pub(super) fn named<'a>(resolution: &'a Resolution, name: &str) -> Option<&'a WorldEntry> {
    resolution.entries.iter().find(|entry| entry.name == name)
}

/// FR-023: the row holds the field that differs and not the entry. A field
/// set back to what the book says leaves the delta, and a change that leaves
/// nothing different leaves no delta at all.
#[tokio::test]
async fn a_change_stores_only_what_differs() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;

    let held = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("12")), ("armour", clear("15"))]),
    )
    .await
    .unwrap()
    .expect("hits differ from the book");

    assert_eq!(held.form, DeltaForm::Changed);
    assert_eq!(
        held.field_values,
        Some(serde_json::json!({"hits": {"state": "clear", "value": "12"}})),
        "armour matched the book and must not be stored"
    );
    assert!(held.prose_text.is_none());

    let back = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("7"))]),
    )
    .await
    .unwrap();
    assert!(back.is_none(), "nothing differs, so nothing is held");
    assert!(
        deltas_over(&mut conn, t.world, t.book.id, None)
            .await
            .unwrap()
            .is_empty()
    );
}

/// FR-020 and 050 SC-005: an edit, a hide and an addition in one world reach
/// neither the other world running the same book nor the book itself, whose
/// every stored byte is compared before and after.
#[tokio::test]
async fn a_change_in_one_world_reaches_no_other_world_and_no_base() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    let other = a_world_running(&mut conn, t.owner).await;
    switch_on_pg(&mut conn, t.owner, other, t.book.id)
        .await
        .unwrap();
    let before = base_bytes(&mut conn, t.book.id).await;

    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("12"))]),
    )
    .await
    .unwrap();
    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "feat",
        "Alert",
        Content::Prose("You gain a +10 bonus to initiative.".to_string()),
    )
    .await
    .unwrap();
    hide_entry(&mut conn, t.owner, t.world, t.book.id, "creature", "Orc")
        .await
        .unwrap();
    add_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Mire Hag",
        fields(&[("hits", clear("40"))]),
    )
    .await
    .unwrap();

    let here = read(&mut conn, t.world, t.book.id).await;
    assert_eq!(
        named(&here, "Goblin").unwrap().field_values["hits"]["value"],
        "12"
    );
    assert_eq!(
        named(&here, "Alert").unwrap().prose_text.as_deref(),
        Some("You gain a +10 bonus to initiative.")
    );
    assert!(named(&here, "Orc").is_none());
    assert_eq!(named(&here, "Mire Hag").unwrap().state, EntryState::Added);

    let there = read(&mut conn, other, t.book.id).await;
    assert_eq!(
        named(&there, "Goblin").unwrap().field_values["hits"]["value"],
        "7"
    );
    assert_eq!(
        named(&there, "Goblin").unwrap().state,
        EntryState::Inherited
    );
    assert!(named(&there, "Orc").is_some(), "hidden here, present there");
    assert!(
        named(&there, "Mire Hag").is_none(),
        "added here, absent there"
    );

    assert_eq!(base_bytes(&mut conn, t.book.id).await, before);
}

/// **FR-025a at write time, with two same-named entries in a real book.** A
/// change and a hide over the shared identity are refused, name the count,
/// and write nothing; an addition may not take the identity either; and a
/// read serves both twins untouched.
#[tokio::test]
async fn two_same_named_entries_refuse_every_delta_over_them() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let owner = insert_test_user(&mut test_db());
    let world = a_world_running(&mut conn, owner).await;
    let book = store::import_book_pg(
        &mut conn,
        owner,
        a_book("Limitless Monsters"),
        &[
            a_creature("Goblin", "15", 166),
            a_creature("Goblin", "17", 167),
        ],
    )
    .await
    .unwrap();
    switch_on_pg(&mut conn, owner, world, book.id)
        .await
        .unwrap();
    let before = base_bytes(&mut conn, book.id).await;

    let changed = change_entry_pg(
        &mut conn,
        owner,
        world,
        book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("99"))]),
    )
    .await;
    assert!(
        matches!(changed, Err(DeltaError::Ambiguous { count: 2, .. })),
        "{changed:?}"
    );
    let refusal = changed.unwrap_err().to_string();
    assert!(
        refusal.contains("2 creature entries named \"Goblin\""),
        "{refusal}"
    );
    assert!(refusal.contains("nothing was changed"), "{refusal}");

    let hidden = hide_entry(&mut conn, owner, world, book.id, "creature", "Goblin").await;
    assert!(
        matches!(hidden, Err(DeltaError::Ambiguous { count: 2, .. })),
        "{hidden:?}"
    );

    let added = add_entry_pg(
        &mut conn,
        owner,
        world,
        book.id,
        "creature",
        "Goblin",
        fields(&[]),
    )
    .await;
    assert!(
        matches!(added, Err(DeltaError::AlreadyInTheBook { .. })),
        "{added:?}"
    );

    assert!(
        deltas_over(&mut conn, world, book.id, None)
            .await
            .unwrap()
            .is_empty()
    );
    let read = read(&mut conn, world, book.id).await;
    assert_eq!(read.entries.len(), 2);
    assert!(read.entries.iter().all(|entry| entry.ambiguous));
    assert!(
        read.entries
            .iter()
            .all(|entry| entry.state == EntryState::Inherited)
    );
    assert_eq!(base_bytes(&mut conn, book.id).await, before);
}

/// FR-025a at read time: a change written while the identity was unique, and
/// a re-read of the book that then finds a second goblin. The change attaches
/// to neither and is reported, rather than applied to whichever row the
/// query returned first.
#[tokio::test]
async fn a_delta_whose_identity_gains_a_twin_stops_attaching_and_is_reported() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    let held = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("99"))]),
    )
    .await
    .unwrap()
    .unwrap();

    store::replace_entries_pg(
        &mut conn,
        t.owner,
        t.book.id,
        "reader-test-2",
        &[
            a_creature("Goblin", "15", 166),
            a_creature("Goblin", "17", 300),
        ],
    )
    .await
    .unwrap();

    let read = read(&mut conn, t.world, t.book.id).await;
    assert!(
        read.entries
            .iter()
            .all(|entry| entry.field_values["hits"]["value"] == "7"),
        "{:?}",
        read.entries
    );
    assert_eq!(read.unattached.len(), 1);
    assert_eq!(read.unattached[0].0.id, held.id);
    assert_eq!(read.unattached[0].1, Unattached::Ambiguous { count: 2 });
    assert_eq!(
        deltas_over(&mut conn, t.world, t.book.id, None)
            .await
            .unwrap()
            .len(),
        1,
        "reported, and still held (FR-027)"
    );
}

/// **T073, FR-052 and FR-052a.** On one screen of one uploaded book: a changed
/// entry and a hidden entry are uploaded and may not be shared; an added entry
/// is authored and may. Asked through what the world reads, and through
/// [`origin_of_delta_entry`], which is what the collection invariant calls.
#[tokio::test]
async fn a_changed_entry_is_uploaded_and_an_added_one_is_authored() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    assert_eq!(t.book.origin, ContentOrigin::Uploaded);

    let changed = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("12"))]),
    )
    .await
    .unwrap()
    .unwrap();
    let hidden = hide_entry(&mut conn, t.owner, t.world, t.book.id, "creature", "Orc")
        .await
        .unwrap();
    let added = add_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Mire Hag",
        fields(&[("hits", clear("40"))]),
    )
    .await
    .unwrap();

    assert_eq!(changed.origin, ContentOrigin::Uploaded);
    assert_eq!(hidden.origin, ContentOrigin::Uploaded);
    assert_eq!(added.origin, ContentOrigin::Authored);

    for (delta, origin) in [
        (&changed, ContentOrigin::Uploaded),
        (&hidden, ContentOrigin::Uploaded),
        (&added, ContentOrigin::Authored),
    ] {
        assert_eq!(
            origin_of_delta_entry(&mut conn, delta.id).await.unwrap(),
            Some(origin),
            "{:?}",
            delta.form
        );
    }
    assert_eq!(
        origin_of_delta_entry(&mut conn, Uuid::now_v7())
            .await
            .unwrap(),
        None,
        "an id nobody wrote is not evidence of authorship"
    );

    let (_, shown) = world_reads_pg(&mut conn, t.world, t.book.id, None, true)
        .await
        .unwrap();
    let goblin = named(&shown, "Goblin").unwrap();
    let hag = named(&shown, "Mire Hag").unwrap();
    assert!(!goblin.origin.may_be_shared());
    assert!(!named(&shown, "Orc").unwrap().origin.may_be_shared());
    assert!(hag.origin.may_be_shared());
    assert_eq!(
        hag.id, added.id,
        "an addition is addressed by its delta's id"
    );
}

/// FR-052 made unrepresentable: going around this module with SQL, a change
/// cannot be written as authored, an addition cannot be written as uploaded,
/// and a change cannot be turned into an addition in place — which is the
/// edit that would make an uploaded sword shareable.
#[tokio::test]
async fn the_database_refuses_an_origin_the_form_does_not_carry() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;

    async fn raw(
        conn: &mut PgConnection,
        t: &Table,
        form: &str,
        origin: &str,
        name: &str,
        fields: &str,
    ) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
        sqlx::query!(
            r#"INSERT INTO world_entry_deltas
                   (id, world_id, compendium_id, kind, name, form, origin, field_values)
               VALUES ($1, $2, $3, 'creature', $4, CAST($5::text AS "DeltaForm"),
                       CAST($6::text AS "ContentOrigin"), CAST($7::text AS jsonb))"#,
            Uuid::now_v7(),
            t.world,
            t.book.id,
            name,
            form,
            origin,
            literal(fields),
        )
        .execute(&mut *conn)
        .await
    }

    let as_authored = raw(
        &mut conn,
        &t,
        "Changed",
        "Authored",
        "Goblin",
        "'{\"hits\":{\"state\":\"unread\"}}'",
    )
    .await;
    assert!(
        as_authored.is_err(),
        "a change to an uploaded entry is uploaded"
    );
    let as_uploaded = raw(&mut conn, &t, "Added", "Uploaded", "Mire Hag", "'{}'").await;
    assert!(as_uploaded.is_err(), "an addition is authored");

    let changed = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("12"))]),
    )
    .await
    .unwrap()
    .unwrap();
    let flipped = sqlx::query!(
        "UPDATE world_entry_deltas SET form = 'Added', origin = 'Authored' WHERE id = $1",
        changed.id
    )
    .execute(&mut *conn)
    .await;
    let message = flipped.expect_err("the flip must be refused").to_string();
    assert!(message.contains("FR-052"), "{message}");
    let form_only = sqlx::query!(
        "UPDATE world_entry_deltas SET form = 'Added', prose_text = NULL WHERE id = $1",
        changed.id
    )
    .execute(&mut *conn)
    .await;
    assert!(
        form_only.is_err(),
        "an addition over an uploaded book is authored, not uploaded"
    );

    let renamed = sqlx::query!(
        "UPDATE world_entry_deltas SET name = 'Orc' WHERE id = $1",
        changed.id
    )
    .execute(&mut *conn)
    .await;
    assert!(renamed.is_err(), "a rename is a hide and an addition");
}

/// FR-023's shape made structural: a hidden entry holds no content, a change
/// holds something and not nothing, and a delta over a book this world has
/// not switched on cannot exist.
#[tokio::test]
async fn the_database_refuses_deltas_of_the_wrong_shape() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    let unlisted = store::import_book_pg(&mut conn, t.owner, a_book("Volo's"), &[])
        .await
        .unwrap();

    async fn attempt(
        conn: &mut PgConnection,
        world: Uuid,
        compendium: Uuid,
        form: &str,
        fields: &str,
        prose: &str,
    ) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
        sqlx::query!(
            r#"INSERT INTO world_entry_deltas
                   (id, world_id, compendium_id, kind, name, form, origin, field_values,
                    prose_text)
               VALUES ($1, $2, $3, 'creature', 'Goblin', CAST($4::text AS "DeltaForm"),
                       'Uploaded', CAST($5::text AS jsonb), $6)"#,
            Uuid::now_v7(),
            world,
            compendium,
            form,
            literal(fields),
            literal(prose),
        )
        .execute(&mut *conn)
        .await
    }

    for (why, compendium, form, fields, prose) in [
        (
            "hidden with content",
            t.book.id,
            "Hidden",
            "'{\"a\":1}'",
            "NULL",
        ),
        ("hidden with prose", t.book.id, "Hidden", "NULL", "'text'"),
        ("an empty change", t.book.id, "Changed", "'{}'", "NULL"),
        ("a change of nothing", t.book.id, "Changed", "NULL", "NULL"),
        (
            "a change of both",
            t.book.id,
            "Changed",
            "'{\"a\":1}'",
            "'text'",
        ),
        (
            "fields that are not an object",
            t.book.id,
            "Changed",
            "'[1]'",
            "NULL",
        ),
        (
            "a book not on the list",
            unlisted.id,
            "Hidden",
            "NULL",
            "NULL",
        ),
    ] {
        assert!(
            attempt(&mut conn, t.world, compendium, form, fields, prose)
                .await
                .is_err(),
            "{why} must be refused"
        );
    }
}

/// FR-024: a person sees what the book says beside what the world says, puts
/// it back, and the world reads the book again. Restoring an addition takes
/// it out. Restoring what was never changed is refused rather than a silent
/// success.
#[tokio::test]
async fn a_changed_entry_shows_what_it_was_and_can_be_put_back() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;

    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("12"))]),
    )
    .await
    .unwrap();
    hide_entry(&mut conn, t.owner, t.world, t.book.id, "creature", "Orc")
        .await
        .unwrap();
    add_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "feat",
        "Table Rule",
        Content::Prose("Crits explode.".to_string()),
    )
    .await
    .unwrap();

    let goblin = world_entry(&mut conn, t.world, t.book.id, "creature", "Goblin")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(goblin.field_values["hits"]["value"], "12");
    assert_eq!(
        goblin.before.unwrap().field_values["hits"]["value"],
        "7",
        "what it was before is the book's reading"
    );

    for (kind, name) in [
        ("creature", "Goblin"),
        ("creature", "Orc"),
        ("feat", "Table Rule"),
    ] {
        restore_entry(&mut conn, t.owner, t.world, t.book.id, kind, name)
            .await
            .unwrap();
    }

    let read = read(&mut conn, t.world, t.book.id).await;
    let goblin = named(&read, "Goblin").unwrap();
    assert_eq!(goblin.state, EntryState::Inherited);
    assert_eq!(goblin.field_values["hits"]["value"], "7");
    assert!(named(&read, "Orc").is_some());
    assert!(named(&read, "Table Rule").is_none());

    let again = restore_entry(&mut conn, t.owner, t.world, t.book.id, "creature", "Goblin").await;
    assert!(
        matches!(again, Err(DeltaError::NothingToRestore { .. })),
        "{again:?}"
    );
}

/// FR-028: a world that goes takes its deltas, and nothing of the base or of
/// another world's deltas over the same book.
#[tokio::test]
async fn removing_a_world_removes_its_deltas_and_nothing_else() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    let other = a_world_running(&mut conn, t.owner).await;
    switch_on_pg(&mut conn, t.owner, other, t.book.id)
        .await
        .unwrap();

    for world in [t.world, other] {
        change_entry_pg(
            &mut conn,
            t.owner,
            world,
            t.book.id,
            "creature",
            "Goblin",
            fields(&[("hits", clear("12"))]),
        )
        .await
        .unwrap();
        add_entry_pg(
            &mut conn,
            t.owner,
            world,
            t.book.id,
            "creature",
            "Mire Hag",
            fields(&[]),
        )
        .await
        .unwrap();
    }
    let before = base_bytes(&mut conn, t.book.id).await;

    sqlx::query!("DELETE FROM worlds WHERE id = $1", t.world)
        .execute(&mut *conn)
        .await
        .unwrap();

    let gone = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM world_entry_deltas WHERE world_id = $1"#,
        t.world
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(gone, 0);
    assert_eq!(
        deltas_over(&mut conn, other, t.book.id, None)
            .await
            .unwrap()
            .len(),
        2
    );
    assert_eq!(base_bytes(&mut conn, t.book.id).await, before);
    let there = read(&mut conn, other, t.book.id).await;
    assert_eq!(
        named(&there, "Goblin").unwrap().field_values["hits"]["value"],
        "12"
    );
}

/// FR-020a, ADR-099: the Owner, a Game Master and a Trusted Player may change
/// what a world inherited; a Player and a stranger may not, by any of the four
/// writes.
#[tokio::test]
async fn who_may_change_what_a_world_inherited() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;

    let member = |role: &str| {
        let user = insert_test_user(&mut test_db());
        insert_test_world_member(&mut test_db(), t.world, user, role);
        user
    };
    let game_master = member("GM");
    let trusted = member("TrustedPlayer");
    let player = member("Player");
    let stranger = insert_test_user(&mut test_db());

    for (who, caller, may) in [
        ("Owner", t.owner, true),
        ("Game Master", game_master, true),
        ("Trusted Player", trusted, true),
        ("Player", player, false),
        ("stranger", stranger, false),
    ] {
        fn refused<T>(result: &Result<T, DeltaError>) -> bool {
            matches!(
                result,
                Err(DeltaError::Book(BookListError::MayNotManageBooks))
            )
        }
        let name = format!("Added by {who}");

        let changed = change_entry_pg(
            &mut conn,
            caller,
            t.world,
            t.book.id,
            "creature",
            "Goblin",
            fields(&[("hits", clear("12"))]),
        )
        .await;
        let hidden = hide_entry(&mut conn, caller, t.world, t.book.id, "creature", "Orc").await;
        let added = add_entry_pg(
            &mut conn,
            caller,
            t.world,
            t.book.id,
            "creature",
            &name,
            fields(&[]),
        )
        .await;

        if may {
            assert!(changed.is_ok(), "{who}: {changed:?}");
            assert!(hidden.is_ok(), "{who}: {hidden:?}");
            assert!(added.is_ok(), "{who}: {added:?}");
            let restored =
                restore_entry(&mut conn, caller, t.world, t.book.id, "creature", "Orc").await;
            assert!(restored.is_ok(), "{who}: {restored:?}");
            restore_entry(&mut conn, caller, t.world, t.book.id, "creature", "Goblin")
                .await
                .unwrap();
        } else {
            assert!(refused(&changed), "{who}: {changed:?}");
            assert!(refused(&hidden), "{who}: {hidden:?}");
            assert!(refused(&added), "{who}: {added:?}");
            let restored =
                restore_entry(&mut conn, caller, t.world, t.book.id, "creature", "Goblin").await;
            assert!(refused(&restored), "{who}");
        }
    }

    let held = deltas_over(&mut conn, t.world, t.book.id, None)
        .await
        .unwrap();
    let names: Vec<_> = held.iter().map(|delta| delta.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Added by Game Master",
            "Added by Owner",
            "Added by Trusted Player"
        ],
        "only what the three trusted roles added remains"
    );
    assert!(held.iter().all(|delta| delta.changed_by.is_some()));
}

/// FR-042: a world that has moved to another system is not reading the book,
/// so it may not change it either.
#[tokio::test]
async fn a_book_the_world_no_longer_matches_cannot_be_changed() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    sqlx::query!(
        "UPDATE worlds SET game_system_id = 'another-system' WHERE id = $1",
        t.world
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    let changed = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        fields(&[("hits", clear("12"))]),
    )
    .await;
    assert!(
        matches!(
            changed,
            Err(DeltaError::Book(BookListError::SystemMismatch { .. }))
        ),
        "{changed:?}"
    );
}

/// 049 FR-001b carried into the delta: prose has no fields to change, and an
/// anchored entry has no prose.
#[tokio::test]
async fn a_change_keeps_prose_and_fields_apart() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;

    let on_prose = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "feat",
        "Alert",
        fields(&[("hits", clear("1"))]),
    )
    .await;
    assert!(
        matches!(on_prose, Err(DeltaError::ProseHasNoFields { .. })),
        "{on_prose:?}"
    );
    let on_fields = change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Goblin",
        Content::Prose("A goblin.".to_string()),
    )
    .await;
    assert!(
        matches!(on_fields, Err(DeltaError::FieldsHaveNoProse { .. })),
        "{on_fields:?}"
    );
}
