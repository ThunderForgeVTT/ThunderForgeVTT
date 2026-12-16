//! A world's changes synced back to their collection, against a real database
//! (spec 049 T096 to T099, spec 050 FR-100 to FR-105).

use super::*;
use crate::compendium::collections::{create_collection_pg, write_entry_pg};
use crate::compendium::store;
use crate::compendium::versions::{self, At};
use crate::library::book_list::switch_on_pg;
use crate::library::deltas::tests::{
    SYSTEM, Table, a_table, a_world_running, clear, fields, named, read,
};
use crate::library::deltas::{Content, add_entry_pg, change_entry_pg, hide_entry};
use crate::test_support::pg::{insert_test_user, insert_test_world_member, test_db};
use crate::test_support::test_app_state;

/// An owner, a world running a collection with a hag, an eel and a feat.
async fn a_collection_table(conn: &mut PgConnection) -> Table {
    let owner = insert_test_user(&mut test_db());
    let world = a_world_running(conn, owner).await;
    let collection = create_collection_pg(conn, owner, "Fen Folk", SYSTEM)
        .await
        .unwrap();
    for (name, value) in [("Mire Hag", "17"), ("Bog Eel", "12")] {
        write_entry_pg(
            conn,
            owner,
            collection.id,
            "creature",
            name,
            fields(&[("armour", clear(value))]),
        )
        .await
        .unwrap();
    }
    write_entry_pg(
        conn,
        owner,
        collection.id,
        "feat",
        "Bog-Born",
        Content::Prose("You do not sink.".to_string()),
    )
    .await
    .unwrap();
    switch_on_pg(conn, owner, world, collection.id)
        .await
        .unwrap();
    let book = store::load_pg(conn, owner, collection.id).await.unwrap();
    Table { owner, world, book }
}

async fn held(conn: &mut PgConnection, world: Uuid, book: Uuid) -> Vec<String> {
    deltas_over(conn, world, book, None)
        .await
        .unwrap()
        .into_iter()
        .map(|delta| delta.name)
        .collect()
}

/// **T096, T099, FR-100, FR-104, FR-105, US6 scenarios 1 to 6.** A change, a
/// hide and an addition go back to the collection as one new version. The
/// syncing world no longer holds them and reads them as the collection; a
/// world started afterwards inherits them; another world's delta over the
/// hidden entry is named as stranded, not dropped; and the version before the
/// sync can be put back.
#[tokio::test]
async fn a_sync_back_lands_as_a_version_and_leaves_the_world() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_collection_table(&mut conn).await;
    let neighbour = a_world_running(&mut conn, t.owner).await;
    switch_on_pg(&mut conn, t.owner, neighbour, t.book.id)
        .await
        .unwrap();

    change_entry_pg(
        &mut conn,
        t.owner,
        neighbour,
        t.book.id,
        "creature",
        "Bog Eel",
        fields(&[("armour", clear("14"))]),
    )
    .await
    .unwrap();
    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Mire Hag",
        fields(&[("hits", clear("60"))]),
    )
    .await
    .unwrap();
    hide_entry(
        &mut conn, t.owner, t.world, t.book.id, "creature", "Bog Eel",
    )
    .await
    .unwrap();
    add_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Will-o-Wisp",
        fields(&[("armour", clear("19"))]),
    )
    .await
    .unwrap();

    let plan = plan_sync_back_pg(&mut conn, t.owner, t.world, t.book.id)
        .await
        .unwrap();
    assert_eq!(plan.base_version, t.book.base_version);
    let mut described: Vec<(&str, &str)> = plan
        .changes
        .iter()
        .map(|change| {
            let word = match change {
                ShelfChange::Rewritten { .. } => "rewritten",
                ShelfChange::TakenOut { .. } => "taken out",
                ShelfChange::Added { .. } => "added",
            };
            (change.identity().1, word)
        })
        .collect();
    described.sort();
    assert_eq!(
        described,
        vec![
            ("Bog Eel", "taken out"),
            ("Mire Hag", "rewritten"),
            ("Will-o-Wisp", "added")
        ]
    );
    assert!(plan.staying.is_empty());

    let landed = sync_back_pg(&mut conn, t.owner, t.world, t.book.id, &plan.stamp)
        .await
        .unwrap();
    assert_eq!(landed.base_version, t.book.base_version + 1);

    // FR-105: the world holds none of it, and reads it as the collection.
    assert!(held(&mut conn, t.world, t.book.id).await.is_empty());
    let here = read(&mut conn, t.world, t.book.id).await;
    let hag = named(&here, "Mire Hag").unwrap();
    assert_eq!(hag.state, EntryState::Inherited);
    assert_eq!(hag.field_values["hits"]["value"], serde_json::json!("60"));
    assert_eq!(hag.field_values["armour"]["value"], serde_json::json!("17"));
    assert_eq!(
        named(&here, "Will-o-Wisp").unwrap().state,
        EntryState::Inherited
    );
    assert!(named(&here, "Bog Eel").is_none());

    // A world started afterwards inherits the synced version.
    let later = a_world_running(&mut conn, t.owner).await;
    switch_on_pg(&mut conn, t.owner, later, t.book.id)
        .await
        .unwrap();
    let there = read(&mut conn, later, t.book.id).await;
    assert_eq!(
        named(&there, "Mire Hag").unwrap().field_values["hits"]["value"],
        serde_json::json!("60")
    );
    assert!(named(&there, "Will-o-Wisp").is_some());

    // The neighbour's change over the eel is still stored, and named.
    assert_eq!(held(&mut conn, neighbour, t.book.id).await, vec!["Bog Eel"]);
    assert_eq!(landed.stranded.len(), 1);
    assert_eq!(landed.stranded[0].world_id, neighbour);
    assert_eq!(landed.stranded[0].deltas[0].1, Unattached::NoSuchEntry);

    // FR-104: the version before the sync is kept and can be put back.
    let history = versions::history_pg(&mut conn, t.owner, t.book.id)
        .await
        .unwrap();
    assert!(history[0].replaced_by.starts_with("Synced from "));
    assert_eq!(history[0].version, t.book.base_version);
    versions::restore_pg(&mut conn, t.owner, t.book.id, t.book.base_version)
        .await
        .unwrap();
    let back = versions::read_at_pg(&mut conn, t.owner, t.book.id, At::Current)
        .await
        .unwrap();
    let names: Vec<&str> = back.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, vec!["Bog Eel", "Mire Hag", "Bog-Born"]);
    assert!(
        read(&mut conn, neighbour, t.book.id)
            .await
            .unattached
            .is_empty(),
        "the eel is back"
    );
}

/// **FR-103.** What lands is what was shown: a stamp from before a further
/// change is refused and changes nothing, and nothing to sync is said so.
#[tokio::test]
async fn a_sync_back_refuses_a_plan_that_moved_on() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_collection_table(&mut conn).await;

    let nothing = plan_sync_back_pg(&mut conn, t.owner, t.world, t.book.id)
        .await
        .unwrap();
    assert!(nothing.changes.is_empty());
    assert!(matches!(
        sync_back_pg(&mut conn, t.owner, t.world, t.book.id, &nothing.stamp).await,
        Err(DeltaError::NothingToSync)
    ));

    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Mire Hag",
        fields(&[("hits", clear("60"))]),
    )
    .await
    .unwrap();
    let shown = plan_sync_back_pg(&mut conn, t.owner, t.world, t.book.id)
        .await
        .unwrap();
    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Mire Hag",
        fields(&[("hits", clear("61"))]),
    )
    .await
    .unwrap();
    assert!(matches!(
        sync_back_pg(&mut conn, t.owner, t.world, t.book.id, &shown.stamp).await,
        Err(DeltaError::SyncPlanChanged)
    ));

    // The shelf moving on stales it too.
    let fresh = plan_sync_back_pg(&mut conn, t.owner, t.world, t.book.id)
        .await
        .unwrap();
    write_entry_pg(
        &mut conn,
        t.owner,
        t.book.id,
        "creature",
        "Newt",
        fields(&[("armour", clear("10"))]),
    )
    .await
    .unwrap();
    assert!(matches!(
        sync_back_pg(&mut conn, t.owner, t.world, t.book.id, &fresh.stamp).await,
        Err(DeltaError::SyncPlanChanged)
    ));
    assert_eq!(held(&mut conn, t.world, t.book.id).await, vec!["Mire Hag"]);
    assert!(
        versions::history_pg(&mut conn, t.owner, t.book.id)
            .await
            .unwrap()
            .iter()
            .all(|past| !past.replaced_by.starts_with("Synced"))
    );
}

/// **T097, FR-101, FR-102.** No sync back into an imported book, for anyone,
/// at any volume, with the reason given — and the world's changes stay.
#[tokio::test]
async fn an_imported_book_never_syncs_back() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_table(&mut conn).await;
    let game_master = insert_test_user(&mut test_db());
    insert_test_world_member(&mut test_db(), t.world, game_master, "GM");

    for name in ["Goblin", "Orc"] {
        change_entry_pg(
            &mut conn,
            t.owner,
            t.world,
            t.book.id,
            "creature",
            name,
            fields(&[("hits", clear("99"))]),
        )
        .await
        .unwrap();
    }

    for caller in [t.owner, game_master] {
        let refused = plan_sync_back_pg(&mut conn, caller, t.world, t.book.id)
            .await
            .unwrap_err();
        assert!(
            matches!(&refused, DeltaError::BookNeverSyncsBack { title } if title == "Monster Manual"),
            "{refused}"
        );
        assert!(refused.to_string().contains("stay in this world"));
        assert!(matches!(
            sync_back_pg(&mut conn, caller, t.world, t.book.id, "any stamp").await,
            Err(DeltaError::BookNeverSyncsBack { .. })
        ));
    }
    assert_eq!(
        held(&mut conn, t.world, t.book.id).await,
        vec!["Goblin", "Orc"]
    );
    assert!(
        versions::history_pg(&mut conn, t.owner, t.book.id)
            .await
            .unwrap()
            .is_empty()
    );
}

/// Only the world's owner syncs to the shelf; the table's other managers are
/// told who can, and a player is refused as for any change.
#[tokio::test]
async fn only_the_world_owner_syncs_back() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_collection_table(&mut conn).await;
    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Mire Hag",
        fields(&[("hits", clear("60"))]),
    )
    .await
    .unwrap();

    let member = |role: &str| {
        let user = insert_test_user(&mut test_db());
        insert_test_world_member(&mut test_db(), t.world, user, role);
        user
    };
    let game_master = member("GM");
    let trusted = member("TrustedPlayer");
    let player = member("Player");
    let stamp = plan_sync_back_pg(&mut conn, t.owner, t.world, t.book.id)
        .await
        .unwrap()
        .stamp;

    for caller in [game_master, trusted] {
        assert!(matches!(
            sync_back_pg(&mut conn, caller, t.world, t.book.id, &stamp).await,
            Err(DeltaError::OnlyTheOwnerSyncs)
        ));
    }
    assert!(matches!(
        plan_sync_back_pg(&mut conn, player, t.world, t.book.id).await,
        Err(DeltaError::Book(BookListError::MayNotManageBooks))
    ));
    assert_eq!(held(&mut conn, t.world, t.book.id).await, vec!["Mire Hag"]);
}

/// FR-027 still holds inside the world: an addition the collection has since
/// gained an entry for does not attach, is not synced, and stays.
#[tokio::test]
async fn what_does_not_attach_stays_in_the_world() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.unwrap();
    let t = a_collection_table(&mut conn).await;
    add_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Newt",
        fields(&[("armour", clear("9"))]),
    )
    .await
    .unwrap();
    change_entry_pg(
        &mut conn,
        t.owner,
        t.world,
        t.book.id,
        "creature",
        "Mire Hag",
        fields(&[("hits", clear("60"))]),
    )
    .await
    .unwrap();
    write_entry_pg(
        &mut conn,
        t.owner,
        t.book.id,
        "creature",
        "Newt",
        fields(&[("armour", clear("10"))]),
    )
    .await
    .unwrap();

    let plan = plan_sync_back_pg(&mut conn, t.owner, t.world, t.book.id)
        .await
        .unwrap();
    assert_eq!(plan.changes.len(), 1);
    assert_eq!(plan.staying.len(), 1);
    assert_eq!(plan.staying[0].1, Unattached::ShadowsTheBook);

    let landed = sync_back_pg(&mut conn, t.owner, t.world, t.book.id, &plan.stamp)
        .await
        .unwrap();
    assert_eq!(held(&mut conn, t.world, t.book.id).await, vec!["Newt"]);
    assert_eq!(landed.stranded.len(), 1, "still reported as the world's");
}
