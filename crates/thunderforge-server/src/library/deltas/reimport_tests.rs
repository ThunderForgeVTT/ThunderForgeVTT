//! A book re-read under worlds that have changed it (spec 049 T079 to T082,
//! spec 050 FR-006, FR-026, FR-027).
//!
//! Against a real database, because what these defend is what the rows say
//! afterwards: the base is a new version, the deltas are the same rows, and a
//! re-read that fails partway leaves every byte where it was.

use super::*;
use crate::compendium::store::{self, ImportError};
use crate::content::{Entry, NameState};
use crate::library::book_list::switch_on_pg;
use crate::library::deltas::tests::{
    Table, a_creature, a_table, a_world_running, base_bytes, clear, fields, named, read,
};
use crate::library::deltas::{
    Content, DeltaForm, EntryState, add_entry_pg, change_entry_pg, hide_entry,
};
use crate::test_support::test_app_state;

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

async fn version_of(conn: &mut PgConnection, book: Uuid) -> i32 {
    sqlx::query_scalar!("SELECT base_version FROM compendiums WHERE id = $1", book)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

async fn counts_of(conn: &mut PgConnection, book: Uuid) -> serde_json::Value {
    sqlx::query_scalar!("SELECT entry_counts FROM compendiums WHERE id = $1", book)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

/// Every delta row over the book, whole, in a stable order.
async fn delta_rows(conn: &mut PgConnection, book: Uuid) -> Vec<String> {
    sqlx::query_as!(
        Delta,
        r#"SELECT id, world_id, compendium_id, kind, name,
                  form AS "form: DeltaForm", origin AS "origin: crate::compendium::ContentOrigin",
                  field_values, prose_text, changed_by, created_at, updated_at,
                  written_beside_title
           FROM world_entry_deltas WHERE compendium_id = $1 ORDER BY id"#,
        book
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|delta| format!("{delta:?}"))
    .collect()
}

async fn reread(conn: &mut PgConnection, t: &Table, entries: &[Entry]) -> Result<(), ImportError> {
    store::replace_entries_pg(conn, t.owner, t.book.id, "reader-test-2", entries).await
}

/// **T079, FR-006 and FR-026.** Two worlds each change the book differently;
/// the owner re-reads it with the goblin's armour corrected and a hobgoblin
/// found. The base is version 2 and every entry is a new row, and every delta
/// is the same row still applying: the goblin keeps its changed hits over the
/// corrected armour, the orc stays hidden, the added hag and the rewritten
/// feat are still there. Nothing is reported, because nothing was stranded.
#[tokio::test]
async fn deltas_in_two_worlds_survive_a_reimport() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    let other = a_world_running(&mut conn, t.owner).await;
    switch_on_pg(&mut conn, t.owner, other, t.book.id)
        .await
        .unwrap();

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
        other,
        t.book.id,
        "creature",
        "Mire Hag",
        Content::Prose("Lives in the fen.".to_string()),
    )
    .await
    .unwrap();
    change_entry_pg(
        &mut conn,
        t.owner,
        other,
        t.book.id,
        "feat",
        "Alert",
        Content::Prose("You cannot be surprised.".to_string()),
    )
    .await
    .unwrap();

    assert_eq!(version_of(&mut conn, t.book.id).await, 1);
    let entry_ids_before: Vec<String> = base_bytes(&mut conn, t.book.id)
        .await
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    let deltas_before = delta_rows(&mut conn, t.book.id).await;

    reread(
        &mut conn,
        &t,
        &[
            a_creature("Goblin", "16", 166),
            a_creature("Orc", "13", 246),
            a_creature("Hobgoblin", "18", 186),
            a_feat("Alert", "You gain a +5 bonus to initiative."),
        ],
    )
    .await
    .unwrap();

    assert_eq!(
        version_of(&mut conn, t.book.id).await,
        2,
        "a new version, not an edit"
    );
    let entry_ids_after: Vec<String> = base_bytes(&mut conn, t.book.id)
        .await
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    assert!(
        entry_ids_after
            .iter()
            .all(|after| !entry_ids_before.contains(after)),
        "every entry of the new reading is a new row"
    );
    assert_eq!(
        delta_rows(&mut conn, t.book.id).await,
        deltas_before,
        "not one delta row was touched"
    );

    let first = read(&mut conn, t.world, t.book.id).await;
    let goblin = named(&first, "Goblin").unwrap();
    assert_eq!(goblin.state, EntryState::Changed);
    assert_eq!(goblin.field_values["hits"], serde_json::json!(clear("12")));
    assert_eq!(
        goblin.field_values["armour"],
        serde_json::json!(clear("16")),
        "the change lies over the corrected reading"
    );
    assert!(named(&first, "Orc").is_none(), "still hidden");
    assert!(
        named(&first, "Hobgoblin").is_some(),
        "the new entry is served"
    );
    assert!(first.unattached.is_empty());

    let second = read(&mut conn, other, t.book.id).await;
    assert_eq!(named(&second, "Mire Hag").unwrap().state, EntryState::Added);
    let alert = named(&second, "Alert").unwrap();
    assert_eq!(alert.state, EntryState::Changed);
    assert_eq!(
        alert.prose_text.as_deref(),
        Some("You cannot be surprised.")
    );
    assert!(second.unattached.is_empty());

    assert!(
        unattached_after_reimport_pg(&mut conn, t.book.id)
            .await
            .unwrap()
            .is_empty()
    );
}

/// **T080, FR-027.** The re-read renames the goblin — which Phase 10's rule
/// makes a removal plus an addition — finds a second orc, and finds a real
/// hobgoblin where one world had added its own. Each stranded delta is named,
/// per world, with why; every one is still stored; and the worlds' own reads
/// say the same.
#[tokio::test]
async fn a_delta_that_cannot_attach_is_named_and_kept() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    let other = a_world_running(&mut conn, t.owner).await;
    switch_on_pg(&mut conn, t.owner, other, t.book.id)
        .await
        .unwrap();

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
    change_entry_pg(
        &mut conn,
        t.owner,
        other,
        t.book.id,
        "creature",
        "Orc",
        fields(&[("hits", clear("20"))]),
    )
    .await
    .unwrap();
    add_entry_pg(
        &mut conn,
        t.owner,
        other,
        t.book.id,
        "creature",
        "Hobgoblin",
        fields(&[("armour", clear("17"))]),
    )
    .await
    .unwrap();
    let held_before = delta_rows(&mut conn, t.book.id).await;
    assert_eq!(held_before.len(), 4);

    reread(
        &mut conn,
        &t,
        &[
            a_creature("Goblin Warrior", "15", 166),
            a_creature("Orc", "13", 246),
            a_creature("Orc", "14", 247),
            a_creature("Hobgoblin", "18", 186),
            a_feat("Alert", "You gain a +5 bonus to initiative."),
        ],
    )
    .await
    .unwrap();

    let report = unattached_after_reimport_pg(&mut conn, t.book.id)
        .await
        .unwrap();
    let described: Vec<(Uuid, Vec<(String, DeltaForm, Unattached)>)> = report
        .iter()
        .map(|world| {
            (
                world.world_id,
                world
                    .deltas
                    .iter()
                    .map(|(delta, why)| (delta.name.clone(), delta.form, *why))
                    .collect(),
            )
        })
        .collect();
    let for_world = |world: Uuid| {
        described
            .iter()
            .find(|(id, _)| *id == world)
            .map(|(_, deltas)| deltas.clone())
            .unwrap_or_default()
    };

    assert_eq!(report.len(), 2, "both worlds are named: {described:?}");
    assert_eq!(
        for_world(t.world),
        vec![
            (
                "Goblin".to_string(),
                DeltaForm::Changed,
                Unattached::NoSuchEntry
            ),
            (
                "Orc".to_string(),
                DeltaForm::Hidden,
                Unattached::Ambiguous { count: 2 }
            ),
        ]
    );
    assert_eq!(
        for_world(other),
        vec![
            (
                "Hobgoblin".to_string(),
                DeltaForm::Added,
                Unattached::ShadowsTheBook
            ),
            (
                "Orc".to_string(),
                DeltaForm::Changed,
                Unattached::Ambiguous { count: 2 }
            ),
        ]
    );
    assert!(
        report.iter().all(|world| !world.world_name.is_empty()),
        "each world is named for a person"
    );

    assert_eq!(
        delta_rows(&mut conn, t.book.id).await,
        held_before,
        "reported, not discarded"
    );
    assert_eq!(
        read(&mut conn, t.world, t.book.id).await.unattached.len(),
        2
    );
    assert_eq!(read(&mut conn, other, t.book.id).await.unattached.len(), 2);
}

/// **T081.** A re-read that fails partway — its second batch of rows breaks a
/// constraint after the first batch is already written — leaves the previous
/// base byte for byte, the previous version number, and every delta.
#[tokio::test]
async fn a_reimport_that_fails_partway_changes_nothing() {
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

    let base_before = base_bytes(&mut conn, t.book.id).await;
    let deltas_before = delta_rows(&mut conn, t.book.id).await;
    let counts_before = counts_of(&mut conn, t.book.id).await;

    // Six hundred good creatures fill the first batch of five hundred and
    // start the second; the last entry is prose that also carries fields,
    // which the table refuses (`compendium_entries_prose_has_no_fields`).
    let mut broken: Vec<Entry> = (0..600)
        .map(|n| a_creature(&format!("Kobold {n:03}"), "12", 195))
        .collect();
    let mut both = a_feat("Tough", "Your hit point maximum increases.");
    both.values = [("hits".to_string(), clear("2"))].into_iter().collect();
    broken.push(both);

    let failed = reread(&mut conn, &t, &broken).await;
    assert!(
        // Spec 109: the sqlx path reports the database's refusal as `Sql`.
        matches!(failed, Err(ImportError::Sql(_))),
        "the database refused it, inside the write: {failed:?}"
    );

    assert_eq!(
        base_bytes(&mut conn, t.book.id).await,
        base_before,
        "the base"
    );
    assert_eq!(version_of(&mut conn, t.book.id).await, 1, "the version");
    assert_eq!(
        delta_rows(&mut conn, t.book.id).await,
        deltas_before,
        "the deltas"
    );
    let counts_after = counts_of(&mut conn, t.book.id).await;
    assert_eq!(counts_after, counts_before, "the shelf's counts");
    assert_eq!(
        named(&read(&mut conn, t.world, t.book.id).await, "Goblin")
            .unwrap()
            .state,
        EntryState::Changed,
        "and the world still reads its change"
    );
}
