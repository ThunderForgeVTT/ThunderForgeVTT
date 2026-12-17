//! Spec 113 US1 (T016): lore links itself as it is written.

use super::*;
use crate::graphql::lore_wiki::add_lore_alias_impl;
use crate::graphql::mutations_lore::{
    CreateLoreEntryInput, UpdateLoreEntryInput, create_lore_entry_impl, update_lore_entry_impl,
};
use crate::models::LoreEntry;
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

async fn entry(state: &AppState, t: &Table, title: &str, content: &str, hidden: bool) -> LoreEntry {
    create_lore_entry_impl(
        state,
        t.gm,
        false,
        CreateLoreEntryInput {
            world_id: t.world,
            title: title.into(),
            content: Some(content.into()),
            hidden: Some(hidden),
        },
    )
    .await
    .expect("create")
}

async fn save(state: &AppState, who: Uuid, e: &LoreEntry, content: &str) -> LoreEntry {
    update_lore_entry_impl(
        state,
        who,
        false,
        UpdateLoreEntryInput {
            lore_entry_id: e.id,
            title: None,
            content: Some(content.into()),
            expected_current_revision_id: e.current_revision_id,
        },
    )
    .await
    .expect("save")
}

#[test]
fn only_the_first_mention_is_linked_and_existing_links_count() {
    let hesk = Uuid::now_v7();
    let targets = vec![(hesk, vec!["Mother Hesk".to_owned(), "Hesk".to_owned()])];
    let (text, made) = link_text("Hesk smiled. Mother Hesk, they said; Hesk again.", &targets);
    assert_eq!(text, "[[Hesk]] smiled. Mother Hesk, they said; Hesk again.");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].words, "Hesk");

    let already = not_yet_linked("See [[Mother Hesk]]. Hesk.", targets.clone());
    assert!(already.is_empty(), "a target linked by any name is done");
}

#[tokio::test]
async fn a_save_links_names_once_and_never_to_hidden_entries() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let tavern = entry(&state, &t, "The Cracked Cauldron", "", false).await;
    let hesk = entry(&state, &t, "Mother Hesk", "", false).await;
    add_lore_alias_impl(&state, t.gm, false, hesk.id, "Hesk")
        .await
        .unwrap();
    let vault = entry(&state, &t, "The Sealed Vault", "", true).await;
    entry(&state, &t, "Ox", "", false).await;

    let town = entry(
        &state,
        &t,
        "Millbrook",
        "Hesk runs the Cracked Cauldron. Ox drinks there. The Sealed Vault waits.\n\n\
         Hesk again, and the cracked cauldron again.",
        false,
    )
    .await;
    assert_eq!(
        town.content,
        "[[Hesk]] runs [[the Cracked Cauldron]]. Ox drinks there. The Sealed Vault waits.\n\n\
         Hesk again, and the cracked cauldron again."
    );
    assert!(
        !town.content.contains("[[The Sealed Vault]]"),
        "hidden: never linked"
    );
    assert!(
        !town.content.contains("[[Ox]]"),
        "short names are not linked"
    );
    let _ = (tavern, vault);

    let links = lore_auto_links_impl(&state, Viewer::caller(t.gm, false), town.id)
        .await
        .unwrap();
    assert!(
        links
            .iter()
            .any(|l| l.words == "Hesk" && l.made_in_current_revision)
    );
    let players = lore_auto_links_impl(&state, Viewer::caller(t.player, false), town.id)
        .await
        .unwrap();
    assert!(players.is_empty(), "only editors are told");
}

#[tokio::test]
async fn titles_two_entries_share_are_left_alone() {
    let state = test_app_state();
    let t = table();
    entry(&state, &t, "The Hollow", "", false).await;
    entry(&state, &t, "the hollow", "", false).await;
    let source = entry(&state, &t, "Rumours", "They speak of the Hollow.", false).await;
    assert_eq!(source.content, "They speak of the Hollow.");
}

#[tokio::test]
async fn undo_keeps_the_words_and_the_link_is_not_made_again() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let hesk = entry(&state, &t, "Mother Hesk", "", false).await;
    let town = entry(&state, &t, "Millbrook", "Mother Hesk lives here.", false).await;
    assert_eq!(town.content, "[[Mother Hesk]] lives here.");

    let stale = undo_lore_auto_link_impl(&state, t.gm, false, town.id, hesk.id, None).await;
    assert!(stale.is_err(), "conflict-checked");

    let undone = undo_lore_auto_link_impl(
        &state,
        t.gm,
        false,
        town.id,
        hesk.id,
        town.current_revision_id,
    )
    .await
    .unwrap();
    assert_eq!(undone.content, "Mother Hesk lives here.");
    let again = save(
        &state,
        t.gm,
        &undone,
        "Mother Hesk lives here. Mother Hesk!",
    )
    .await;
    assert!(!again.content.contains("[["), "refused: {}", again.content);
    let links = lore_auto_links_impl(&state, Viewer::caller(t.gm, false), town.id)
        .await
        .unwrap();
    assert!(links.is_empty(), "the undone link is no longer automatic");
}

#[tokio::test]
async fn the_switch_off_saves_words_as_written() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    entry(&state, &t, "Mother Hesk", "", false).await;
    let gm = Viewer::caller(t.gm, false);
    assert!(
        set_lore_auto_link_impl(&state, Viewer::caller(t.player, false), t.world, false)
            .await
            .is_err(),
        "players may not"
    );
    assert!(
        !set_lore_auto_link_impl(&state, gm, t.world, false)
            .await
            .unwrap()
    );
    let town = entry(&state, &t, "Millbrook", "Mother Hesk lives here.", false).await;
    assert_eq!(town.content, "Mother Hesk lives here.");
    set_lore_auto_link_impl(&state, gm, t.world, true)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_link_the_author_removes_is_no_longer_marked() {
    let state = test_app_state();
    let t = table();
    entry(&state, &t, "Mother Hesk", "", false).await;
    let town = entry(&state, &t, "Millbrook", "Mother Hesk lives here.", false).await;
    let gm = Viewer::caller(t.gm, false);
    assert_eq!(
        lore_auto_links_impl(&state, gm, town.id)
            .await
            .unwrap()
            .len(),
        1
    );
    // The author takes the link out by hand and names someone else.
    let saved = save(&state, t.gm, &town, "Nobody lives here.").await;
    assert_eq!(saved.content, "Nobody lives here.");
    assert!(
        lore_auto_links_impl(&state, gm, town.id)
            .await
            .unwrap()
            .is_empty()
    );
}
