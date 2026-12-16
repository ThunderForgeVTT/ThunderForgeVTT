//! Spec 108 US2 (T017): aliases, previews, upkeep and unlinked mentions.

use super::*;
use crate::markdown::links::resolve_title_pg;
use crate::test_support::pg::{
    TestDb, insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn mentions_are_whole_words_outside_links_and_code() {
    let text = "Hesk pours. Heskett does not. [[Hesk]] is linked. `Hesk` is code.\n\n```\nHesk\n```\nMother Hesk laughs; hesk!";
    let found = unlinked_mentions(text, &names(&["Hesk", "Mother Hesk"]));
    let words: Vec<&str> = found.iter().map(|(s, e)| &text[*s..*e]).collect();
    assert_eq!(words, vec!["Hesk", "Mother Hesk", "hesk"]);
}

#[test]
fn a_mention_becomes_a_link_with_the_authors_words() {
    let text = "Ask hesk. Then ask Hesk again.";
    let linked = link_mention(text, &names(&["Hesk"]), 1).expect("second mention");
    assert_eq!(linked, "Ask hesk. Then ask [[Hesk]] again.");
    assert!(link_mention(text, &names(&["Hesk"]), 2).is_none());
    assert_eq!(
        sentence_around(text, unlinked_mentions(text, &names(&["Hesk"]))[1]),
        "Then ask Hesk again."
    );
}

fn write(db: &mut TestDb, entry: Uuid, title: &str, content: &str, hidden: bool) {
    let (title, content) = (title.to_owned(), content.to_owned());
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_lore_entries SET title = $2, content = $3, hidden = $4 WHERE id = $1",
                entry,
                title,
                content,
                hidden,
            )
            .execute(c)
            .await
            .expect("write");
        })
    });
}

struct Table {
    gm: Uuid,
    player: Uuid,
    world: Uuid,
}

fn table(conn: &mut TestDb) -> Table {
    let gm = insert_test_user(conn);
    let player = insert_test_user(conn);
    let world = insert_test_world(conn, gm);
    insert_test_world_member(conn, world, gm, "Owner");
    insert_test_world_member(conn, world, player, "Player");
    Table { gm, player, world }
}

#[tokio::test]
async fn an_alias_resolves_links_and_never_names_two_entries() {
    let state = test_app_state();
    let mut conn = test_db();
    let t = table(&mut conn);
    let hesk = insert_test_lore_entry(&mut conn, t.world, t.gm);
    let tavern = insert_test_lore_entry(&mut conn, t.world, t.gm);
    write(&mut conn, hesk, "Mother Hesk", "", false);
    write(&mut conn, tavern, "The Cracked Cauldron", "", false);

    let alias = add_lore_alias_impl(&state, t.gm, false, hesk, "  Hesk ")
        .await
        .expect("alias");
    assert_eq!(alias.alias, "Hesk");
    let again = add_lore_alias_impl(&state, t.gm, false, tavern, "hesk").await;
    assert!(again.unwrap_err().message.contains("Mother Hesk"));
    let titled = add_lore_alias_impl(&state, t.gm, false, hesk, "the cracked cauldron").await;
    assert!(titled.unwrap_err().message.contains("The Cracked Cauldron"));
    assert!(
        add_lore_alias_impl(&state, t.player, false, hesk, "Old Hesk")
            .await
            .is_err()
    );

    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let found = resolve_title_pg(&mut conn, t.world, "HESK", &LinkReader::game_master())
        .await
        .unwrap();
    assert!(matches!(found, Some(crate::markdown::links::LinkTarget::LoreEntry(id)) if id == hesk));
    drop(conn);

    assert!(
        remove_lore_alias_impl(&state, t.gm, false, alias.id)
            .await
            .unwrap()
    );
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    assert!(
        resolve_title_pg(&mut conn, t.world, "Hesk", &LinkReader::game_master())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_preview_says_no_more_than_the_link_does() {
    let state = test_app_state();
    let mut conn = test_db();
    let t = table(&mut conn);
    let open = insert_test_lore_entry(&mut conn, t.world, t.gm);
    let hidden = insert_test_lore_entry(&mut conn, t.world, t.gm);
    write(
        &mut conn,
        open,
        "The Cauldron",
        "A crooked tavern.\n\n:::secret ab12cd\nQuillfeather.\n:::\n",
        false,
    );
    write(&mut conn, hidden, "The Pact", "Signed in blood.", true);

    let player = Viewer::caller(t.player, false);
    let seen = lore_link_preview_impl(&state, player, t.world, open)
        .await
        .unwrap()
        .expect("visible");
    assert_eq!(seen.excerpt, "A crooked tavern.");
    assert!(
        lore_link_preview_impl(&state, player, t.world, hidden)
            .await
            .unwrap()
            .is_none()
    );
    let gm = Viewer::caller(t.gm, false);
    let gm_sees = lore_link_preview_impl(&state, gm, t.world, open)
        .await
        .unwrap()
        .unwrap();
    assert!(gm_sees.excerpt.contains("Quillfeather"));
}

#[tokio::test]
async fn upkeep_lists_wanted_orphans_stale_drafts_and_duplicates_for_the_game_master_only() {
    let state = test_app_state();
    let mut conn = test_db();
    let t = table(&mut conn);
    let asker = insert_test_lore_entry(&mut conn, t.world, t.gm);
    let lonely = insert_test_lore_entry(&mut conn, t.world, t.gm);
    let twin_a = insert_test_lore_entry(&mut conn, t.world, t.gm);
    let twin_b = insert_test_lore_entry(&mut conn, t.world, t.gm);
    write(&mut conn, lonely, "Lonely", "Nobody links here.", true);
    write(&mut conn, twin_a, "Twin", "[[Lonely Not]]", false);
    write(&mut conn, twin_b, "twin", "", false);
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_lore_entries SET updated_at = $2 WHERE id = $1",
                lonely,
                Utc::now().naive_utc() - Duration::days(40),
            )
            .execute(c)
            .await
            .unwrap();
        })
    });
    // Saved through the write path, so its links are stored.
    let content = "Ask about [[The Humming Order]] and [[Twin]].".to_string();
    let current = {
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        sqlx::query_scalar!(
            "SELECT current_revision_id FROM world_lore_entries WHERE id = $1",
            asker
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap()
    };
    crate::graphql::mutations_lore::update_lore_entry_impl(
        &state,
        t.gm,
        false,
        crate::graphql::mutations_lore::UpdateLoreEntryInput {
            lore_entry_id: asker,
            title: Some("Asker".into()),
            content: Some(content),
            expected_current_revision_id: current,
        },
    )
    .await
    .expect("save");

    let upkeep = lore_upkeep_impl(&state, Viewer::caller(t.gm, false), t.world)
        .await
        .expect("upkeep");
    let wanted: Vec<&str> = upkeep.wanted.iter().map(|w| w.title.as_str()).collect();
    assert_eq!(wanted, vec!["The Humming Order"]);
    assert_eq!(upkeep.wanted[0].asked_by[0].id, asker);
    assert!(upkeep.orphans.iter().any(|e| e.id == lonely));
    assert!(!upkeep.orphans.iter().any(|e| e.id == asker));
    assert_eq!(
        upkeep.stale_drafts.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![lonely]
    );
    assert_eq!(upkeep.duplicate_titles.len(), 1);
    assert_eq!(upkeep.duplicate_titles[0].entries.len(), 2);

    // An alias answers a wanted title at once.
    add_lore_alias_impl(&state, t.gm, false, lonely, "The Humming Order")
        .await
        .unwrap();
    let after = lore_upkeep_impl(&state, Viewer::caller(t.gm, false), t.world)
        .await
        .unwrap();
    assert!(after.wanted.is_empty());

    assert!(
        lore_upkeep_impl(&state, Viewer::caller(t.player, false), t.world)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_unlinked_mention_is_found_and_made_a_link() {
    let state = test_app_state();
    let mut conn = test_db();
    let t = table(&mut conn);
    let hesk = insert_test_lore_entry(&mut conn, t.world, t.gm);
    let tavern = insert_test_lore_entry(&mut conn, t.world, t.gm);
    write(&mut conn, hesk, "Mother Hesk", "", false);
    write(
        &mut conn,
        tavern,
        "The Cauldron",
        "Mother Hesk keeps the tab. [[Mother Hesk]] again.",
        false,
    );

    let gm = Viewer::caller(t.gm, false);
    let mentions = lore_unlinked_mentions_impl(&state, gm, hesk)
        .await
        .expect("mentions");
    assert_eq!(mentions.len(), 1);
    assert_eq!(mentions[0].sentence, "Mother Hesk keeps the tab.");
    assert!(
        lore_unlinked_mentions_impl(&state, Viewer::caller(t.player, false), hesk)
            .await
            .is_err()
    );

    let linked = link_lore_mention_impl(
        &state,
        t.gm,
        false,
        LinkLoreMentionInput {
            source_entry_id: tavern,
            target_entry_id: hesk,
            occurrence: 0,
            expected_current_revision_id: mentions[0].expected_revision_id,
        },
    )
    .await
    .expect("linked");
    assert_eq!(
        linked.content,
        "[[Mother Hesk]] keeps the tab. [[Mother Hesk]] again."
    );
    assert!(
        lore_unlinked_mentions_impl(&state, gm, hesk)
            .await
            .unwrap()
            .is_empty()
    );

    let stale = link_lore_mention_impl(
        &state,
        t.gm,
        false,
        LinkLoreMentionInput {
            source_entry_id: tavern,
            target_entry_id: hesk,
            occurrence: 0,
            expected_current_revision_id: mentions[0].expected_revision_id,
        },
    )
    .await;
    assert!(stale.is_err(), "a stale revision is refused");
}
