//! Spec 113 US4 (T043): a wiki brought in, and brought in again.

use super::*;
use crate::graphql::mutations_lore::update_lore_entry_impl;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::{pool_of_one, test_app_state};

struct Table {
    gm: Uuid,
    player: Uuid,
    world: Uuid,
}

fn table() -> Table {
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let player = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "Owner");
    insert_test_world_member(&mut db, world, player, "Player");
    Table { gm, player, world }
}

fn page(t: &Table, path: &str, title: &str, content: &str) -> ImportLorePageInput {
    ImportLorePageInput {
        world_id: t.world,
        source: "wiki.example".into(),
        path: path.into(),
        title: title.into(),
        content: content.into(),
        parent_path: None,
        hidden: false,
        tags: Vec::new(),
        aliases: Vec::new(),
        kind: None,
    }
}

#[tokio::test]
async fn a_page_arrives_whole_in_one_call() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let gm = Viewer::caller(t.gm, false);
    let parent = import_lore_page_impl(
        &state,
        gm,
        page(&t, "/en/factions", "Factions", "All of them."),
    )
    .await
    .unwrap();
    assert_eq!(parent.outcome, LoreImportOutcome::Created);
    let order = import_lore_page_impl(
        &state,
        gm,
        ImportLorePageInput {
            parent_path: Some("/factions/".into()),
            hidden: true,
            tags: vec!["guild".into()],
            aliases: vec!["The Hummers".into(), "Factions".into()],
            kind: Some("faction".into()),
            ..page(
                &t,
                "/en/factions/humming-order#history",
                "The Humming Order",
                "Bees.",
            )
        },
    )
    .await
    .unwrap();
    assert_eq!(order.outcome, LoreImportOutcome::Created);
    let entry = order.entry.as_ref().unwrap();
    assert_eq!(entry.parent_id, parent.entry.as_ref().map(|e| e.id));
    assert!(entry.hidden);
    assert_eq!(
        order.notes.len(),
        1,
        "the clashing alias is a note: {:?}",
        order.notes
    );
    let found = lore_import_source_impl(
        &state,
        gm,
        t.world,
        "wiki.example",
        "factions/humming-order",
    )
    .await
    .unwrap();
    assert_eq!(found.map(|e| e.id), Some(entry.id));
    assert!(
        lore_import_source_impl(
            &state,
            Viewer::caller(t.player, false),
            t.world,
            "wiki.example",
            "x"
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn a_rerun_updates_only_what_nobody_edited() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let gm = Viewer::caller(t.gm, false);
    let a = import_lore_page_impl(&state, gm, page(&t, "/a", "Alpha", "First."))
        .await
        .unwrap();
    import_lore_page_impl(&state, gm, page(&t, "/b", "Beta", "First."))
        .await
        .unwrap();

    let same = import_lore_page_impl(&state, gm, page(&t, "/a", "Alpha", "First."))
        .await
        .unwrap();
    assert_eq!(same.outcome, LoreImportOutcome::Unchanged);
    let newer = import_lore_page_impl(&state, gm, page(&t, "/a", "Alpha", "Second."))
        .await
        .unwrap();
    assert_eq!(newer.outcome, LoreImportOutcome::Updated);
    assert_eq!(newer.entry.as_ref().unwrap().content, "Second.");

    // Someone edits Beta: the import leaves it alone and says who.
    let beta = lore_import_source_impl(&state, gm, t.world, "wiki.example", "/b")
        .await
        .unwrap()
        .unwrap();
    update_lore_entry_impl(
        &state,
        t.gm,
        false,
        UpdateLoreEntryInput {
            lore_entry_id: beta.id,
            title: None,
            content: Some("Mine now.".into()),
            expected_current_revision_id: beta.current_revision_id,
        },
    )
    .await
    .unwrap();
    let skipped = import_lore_page_impl(&state, gm, page(&t, "/b", "Beta", "Third."))
        .await
        .unwrap();
    assert_eq!(skipped.outcome, LoreImportOutcome::SkippedEdited);
    assert!(skipped.last_edited_by.is_some());
    assert_eq!(skipped.entry.unwrap().content, "Mine now.");

    // A title the import did not make: nothing written.
    let clash = import_lore_page_impl(&state, gm, page(&t, "/c", "alpha", "Other."))
        .await
        .unwrap();
    assert_eq!(clash.outcome, LoreImportOutcome::TitleClash);
    assert!(clash.entry.is_none());
    let _ = a;
}

#[tokio::test]
async fn page_links_become_lore_links_by_path() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let gm = Viewer::caller(t.gm, false);
    import_lore_page_impl(
        &state,
        gm,
        page(&t, "/en/people/hesk", "Mother Hesk", "A witch."),
    )
    .await
    .unwrap();
    let town = import_lore_page_impl(
        &state,
        gm,
        page(
            &t,
            "/en/places/millbrook",
            "Millbrook",
            "Ask [the witch](/en/people/hesk#home) or [the mayor](/people/mayor-tobin). \
             See [the site](https://example.com).",
        ),
    )
    .await
    .unwrap();
    let recap = import_session_recap_impl(
        &state,
        gm,
        ImportSessionRecapInput {
            world_id: t.world,
            source: "wiki.example".into(),
            path: "/sessions/one".into(),
            title: "Session one".into(),
            body: "We met [Hesk](/people/hesk).".into(),
            played_on: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(recap.outcome, LoreImportOutcome::Created);

    let (report, changed) = resolve_imported_lore_links_impl(&state, gm, t.world, "wiki.example")
        .await
        .unwrap();
    assert_eq!(report.entries_changed, 1);
    assert_eq!(changed, vec![town.entry.as_ref().unwrap().id]);
    assert_eq!(
        report.unresolved_paths,
        vec!["people/mayor-tobin".to_owned()]
    );
    let town = lore_import_source_impl(&state, gm, t.world, "wiki.example", "/places/millbrook")
        .await
        .unwrap()
        .unwrap();
    assert!(
        town.content.contains("[[Mother Hesk|the witch]]"),
        "{}",
        town.content
    );
    assert!(town.content.contains("[[Mayor Tobin|the mayor]]"));
    assert!(town.content.contains("(https://example.com)"));

    // Still the import's own: a re-run of the same page is not skipped.
    let again = import_lore_page_impl(
        &state,
        gm,
        page(&t, "/en/places/millbrook", "Millbrook", "Rewritten."),
    )
    .await
    .unwrap();
    assert_eq!(again.outcome, LoreImportOutcome::Updated);
    let recap_again = import_session_recap_impl(
        &state,
        gm,
        ImportSessionRecapInput {
            world_id: t.world,
            source: "wiki.example".into(),
            path: "/sessions/one".into(),
            title: "Session one".into(),
            body: "We met [Hesk](/people/hesk) again.".into(),
            played_on: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(recap_again.outcome, LoreImportOutcome::Updated);
}

#[tokio::test]
async fn players_may_not_import() {
    let state = test_app_state();
    let t = table();
    let refused = import_lore_page_impl(
        &state,
        Viewer::caller(t.player, false),
        page(&t, "/a", "A", "x"),
    )
    .await;
    assert!(refused.is_err());
}
