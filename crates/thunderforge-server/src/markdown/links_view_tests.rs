//! Spec 105 T061 (FR-023a, FR-024, FR-025): whose view a link resolves in,
//! and whose it is read in.

use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::combat::fixtures::{FightTable, OGRE_NAME, table};
use crate::markdown::links::{
    LinkReader, LinkSource, Written, extract_and_resolve_pg, render_links_pg, stored_links_pg,
};
use crate::test_support::{test_app_state, try_test_connection};

/// The fight table. `combat::fixtures::table` is the combat area's, on a
/// Diesel connection.
fn fight_table() -> FightTable {
    table(&mut try_test_connection().expect("connection"))
}

async fn entry(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: Uuid,
    title: &str,
    hidden: bool,
) -> Uuid {
    let id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_lore_entries
             (id, world_id, title, slug, content, created_by, created_at, updated_at, hidden)
         VALUES ($1, $2, $3, $4, '', $5, $6, $6, $7)",
        id,
        world_id,
        title,
        id.to_string(),
        by,
        now,
        hidden,
    )
    .execute(&mut *conn)
    .await
    .expect("entry");
    id
}

/// Saves `body` as `source`'s text, resolved in `writer`'s view.
async fn save(
    conn: &mut PgConnection,
    world_id: Uuid,
    source: Uuid,
    body: &str,
    writer: &LinkReader,
) {
    let (_, links) = extract_and_resolve_pg(conn, world_id, body, writer)
        .await
        .expect("resolve");
    sqlx::query!(
        "DELETE FROM world_lore_links WHERE source_lore_entry_id = $1",
        source
    )
    .execute(&mut *conn)
    .await
    .expect("clear");
    for link in links {
        sqlx::query!(
            "INSERT INTO world_lore_links
                 (id, source_lore_entry_id, raw_title, target_kind, target_lore_entry_id,
                  target_actor_id, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            Uuid::now_v7(),
            source,
            link.raw_title,
            link.target_kind,
            link.target_lore_entry_id,
            link.target_actor_id,
            chrono::Utc::now().naive_utc(),
        )
        .execute(&mut *conn)
        .await
        .expect("link");
    }
}

async fn read(
    conn: &mut PgConnection,
    world_id: Uuid,
    source: Uuid,
    body: &str,
    reader: &LinkReader,
    show_broken: bool,
) -> String {
    let stored = stored_links_pg(conn, LinkSource::LoreEntry(source))
        .await
        .expect("stored");
    render_links_pg(
        conn,
        world_id,
        body,
        Written::Stored(&stored),
        reader,
        show_broken,
    )
    .await
    .expect("render")
}

async fn reader_for(conn: &mut PgConnection, who: Uuid, world_id: Uuid) -> LinkReader {
    LinkReader::for_viewer_pg(conn, Viewer::caller(who, false), world_id)
        .await
        .expect("reader")
}

#[tokio::test]
async fn a_players_link_to_a_hidden_entry_stays_words_for_the_game_master_too() {
    let state = test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    entry(&mut conn, t.world_id, t.gm, "The Duke's Pact", true).await;
    let notes = entry(&mut conn, t.world_id, t.player, "Wren's notes", false).await;
    let player = reader_for(&mut conn, t.player, t.world_id).await;

    // Typing the hidden name tells the player what typing nonsense does.
    let (_, hidden) = extract_and_resolve_pg(&mut conn, t.world_id, "[[The Duke's Pact]]", &player)
        .await
        .expect("resolve");
    let (_, nonsense) =
        extract_and_resolve_pg(&mut conn, t.world_id, "[[The Dukes Pakt]]", &player)
            .await
            .expect("resolve");
    assert_eq!(hidden[0].target_kind, nonsense[0].target_kind);
    assert_eq!(hidden[0].href, nonsense[0].href);

    let body = "I wonder about [[The Duke's Pact]].";
    save(&mut conn, t.world_id, notes, body, &player).await;
    let gm_reads = read(
        &mut conn,
        t.world_id,
        notes,
        body,
        &LinkReader::game_master(),
        false,
    )
    .await;
    assert!(!gm_reads.contains("<a "), "{gm_reads}");
    assert!(gm_reads.contains("Duke"), "the words stay: {gm_reads}");
}

#[tokio::test]
async fn a_game_masters_link_reads_as_words_to_a_player_who_may_not_see_it() {
    let state = test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let pact = entry(&mut conn, t.world_id, t.gm, "The Duke's Pact", true).await;
    let page = entry(&mut conn, t.world_id, t.gm, "Ravenhold", false).await;
    let body = "See [[The Duke's Pact|the pact]] and [[Ravenhold]].";
    save(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
    )
    .await;

    let gm = read(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
        true,
    )
    .await;
    assert!(gm.contains(&format!("/lore/{pact}/view")), "{gm}");

    let player = reader_for(&mut conn, t.player, t.world_id).await;
    let html = read(&mut conn, t.world_id, page, body, &player, false).await;
    assert!(!html.contains(&pact.to_string()), "{html}");
    assert!(
        !html.contains("Duke"),
        "the target's title never reaches them: {html}"
    );
    assert!(html.contains("the pact"));
    assert!(html.contains(&format!("/lore/{page}/view")), "{html}");
}

#[tokio::test]
async fn a_link_written_before_its_target_resolves_once_the_target_exists() {
    let state = test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let page = entry(&mut conn, t.world_id, t.gm, "Ravenhold", false).await;
    let body = "North of [[Old Roads]].";
    save(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
    )
    .await;

    // Leads nowhere: marked for an editor, words for everyone else.
    let editor = read(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
        true,
    )
    .await;
    // Spec 108 (FR-013): for whoever runs the world, a red link that
    // creates the entry it asks for.
    assert!(editor.contains("lore-link-missing"), "{editor}");
    assert!(editor.contains("data-title=\"Old Roads\""), "{editor}");
    let reader = read(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::public(),
        false,
    )
    .await;
    assert!(
        !reader.contains("lore-link-broken") && reader.contains("Old Roads"),
        "{reader}"
    );

    let roads = entry(&mut conn, t.world_id, t.gm, "Old Roads", false).await;
    let later = read(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::public(),
        false,
    )
    .await;
    assert!(later.contains(&format!("/lore/{roads}/view")), "{later}");
}

#[tokio::test]
async fn a_hidden_npc_shown_to_the_party_links_for_its_players() {
    let state = test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let page = entry(&mut conn, t.world_id, t.gm, "Bestiary", false).await;
    let body = format!("Beware [[{OGRE_NAME}]].");
    save(
        &mut conn,
        t.world_id,
        page,
        &body,
        &LinkReader::game_master(),
    )
    .await;

    let reader = reader_for(&mut conn, t.player, t.world_id).await;
    let before = read(&mut conn, t.world_id, page, &body, &reader, false).await;
    assert!(!before.contains("<a "), "{before}");

    crate::graphql::reveals::reveal(
        &mut conn,
        t.world_id,
        t.gm,
        crate::auth::reveals::RevealTarget::Actor,
        t.ogre_actor,
        &[],
    )
    .await
    .expect("query")
    .expect("shown");
    let reader = reader_for(&mut conn, t.player, t.world_id).await;
    let after = read(&mut conn, t.world_id, page, &body, &reader, false).await;
    assert!(
        after.contains(&format!("/actor/{}/view", t.ogre_actor)),
        "{after}"
    );
}
