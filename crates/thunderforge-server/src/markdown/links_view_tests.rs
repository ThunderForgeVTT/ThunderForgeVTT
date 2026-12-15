//! Spec 105 T061 (FR-023a, FR-024, FR-025): whose view a link resolves in,
//! and whose it is read in.

use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::combat::fixtures::{OGRE_NAME, table};
use crate::markdown::links::{
    LinkReader, LinkSource, Written, extract_and_resolve, render_links, stored_links,
};
use crate::schema::{world_lore_entries, world_lore_links};
use crate::test_support::test_app_state;

fn entry(conn: &mut PgConnection, world_id: Uuid, by: Uuid, title: &str, hidden: bool) -> Uuid {
    let id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    diesel::insert_into(world_lore_entries::table)
        .values((
            world_lore_entries::id.eq(id),
            world_lore_entries::world_id.eq(world_id),
            world_lore_entries::title.eq(title),
            world_lore_entries::slug.eq(id.to_string()),
            world_lore_entries::content.eq(""),
            world_lore_entries::created_by.eq(by),
            world_lore_entries::created_at.eq(now),
            world_lore_entries::updated_at.eq(now),
            world_lore_entries::hidden.eq(hidden),
        ))
        .execute(conn)
        .expect("entry");
    id
}

/// Saves `body` as `source`'s text, resolved in `writer`'s view.
fn save(conn: &mut PgConnection, world_id: Uuid, source: Uuid, body: &str, writer: &LinkReader) {
    let (_, links) = extract_and_resolve(conn, world_id, body, writer).expect("resolve");
    diesel::delete(
        world_lore_links::table.filter(world_lore_links::source_lore_entry_id.eq(source)),
    )
    .execute(conn)
    .expect("clear");
    for link in links {
        diesel::insert_into(world_lore_links::table)
            .values((
                world_lore_links::id.eq(Uuid::now_v7()),
                world_lore_links::source_lore_entry_id.eq(source),
                world_lore_links::raw_title.eq(link.raw_title.clone()),
                world_lore_links::target_kind.eq(link.target_kind),
                world_lore_links::target_lore_entry_id.eq(link.target_lore_entry_id),
                world_lore_links::target_actor_id.eq(link.target_actor_id),
                world_lore_links::created_at.eq(chrono::Utc::now().naive_utc()),
            ))
            .execute(conn)
            .expect("link");
    }
}

fn read(
    conn: &mut PgConnection,
    world_id: Uuid,
    source: Uuid,
    body: &str,
    reader: &LinkReader,
    show_broken: bool,
) -> String {
    let stored = stored_links(conn, LinkSource::LoreEntry(source)).expect("stored");
    render_links(
        conn,
        world_id,
        body,
        Written::Stored(&stored),
        reader,
        show_broken,
    )
    .expect("render")
}

#[test]
fn a_players_link_to_a_hidden_entry_stays_words_for_the_game_master_too() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    entry(&mut conn, t.world_id, t.gm, "The Duke's Pact", true);
    let notes = entry(&mut conn, t.world_id, t.player, "Wren's notes", false);
    let player = LinkReader::for_viewer(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .expect("reader");

    // Typing the hidden name tells the player what typing nonsense does.
    let (_, hidden) = extract_and_resolve(&mut conn, t.world_id, "[[The Duke's Pact]]", &player)
        .expect("resolve");
    let (_, nonsense) =
        extract_and_resolve(&mut conn, t.world_id, "[[The Dukes Pakt]]", &player).expect("resolve");
    assert_eq!(hidden[0].target_kind, nonsense[0].target_kind);
    assert_eq!(hidden[0].href, nonsense[0].href);

    let body = "I wonder about [[The Duke's Pact]].";
    save(&mut conn, t.world_id, notes, body, &player);
    let gm_reads = read(
        &mut conn,
        t.world_id,
        notes,
        body,
        &LinkReader::game_master(),
        false,
    );
    assert!(!gm_reads.contains("<a "), "{gm_reads}");
    assert!(gm_reads.contains("Duke"), "the words stay: {gm_reads}");
}

#[test]
fn a_game_masters_link_reads_as_words_to_a_player_who_may_not_see_it() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let pact = entry(&mut conn, t.world_id, t.gm, "The Duke's Pact", true);
    let page = entry(&mut conn, t.world_id, t.gm, "Ravenhold", false);
    let body = "See [[The Duke's Pact|the pact]] and [[Ravenhold]].";
    save(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
    );

    let gm = read(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
        true,
    );
    assert!(gm.contains(&format!("/lore/{pact}/view")), "{gm}");

    let player = LinkReader::for_viewer(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .expect("reader");
    let html = read(&mut conn, t.world_id, page, body, &player, false);
    assert!(!html.contains(&pact.to_string()), "{html}");
    assert!(
        !html.contains("Duke"),
        "the target's title never reaches them: {html}"
    );
    assert!(html.contains("the pact"));
    assert!(html.contains(&format!("/lore/{page}/view")), "{html}");
}

#[test]
fn a_link_written_before_its_target_resolves_once_the_target_exists() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let page = entry(&mut conn, t.world_id, t.gm, "Ravenhold", false);
    let body = "North of [[Old Roads]].";
    save(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
    );

    // Leads nowhere: marked for an editor, words for everyone else.
    let editor = read(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::game_master(),
        true,
    );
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
    );
    assert!(
        !reader.contains("lore-link-broken") && reader.contains("Old Roads"),
        "{reader}"
    );

    let roads = entry(&mut conn, t.world_id, t.gm, "Old Roads", false);
    let later = read(
        &mut conn,
        t.world_id,
        page,
        body,
        &LinkReader::public(),
        false,
    );
    assert!(later.contains(&format!("/lore/{roads}/view")), "{later}");
}

#[test]
fn a_hidden_npc_shown_to_the_party_links_for_its_players() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let page = entry(&mut conn, t.world_id, t.gm, "Bestiary", false);
    let body = format!("Beware [[{OGRE_NAME}]].");
    save(
        &mut conn,
        t.world_id,
        page,
        &body,
        &LinkReader::game_master(),
    );
    let player = |conn: &mut PgConnection| {
        LinkReader::for_viewer(conn, Viewer::caller(t.player, false), t.world_id).expect("reader")
    };

    let reader = player(&mut conn);
    let before = read(&mut conn, t.world_id, page, &body, &reader, false);
    assert!(!before.contains("<a "), "{before}");

    crate::graphql::reveals::reveal_sync(
        &mut conn,
        t.world_id,
        t.gm,
        crate::auth::reveals::RevealTarget::Actor,
        t.ogre_actor,
        &[],
    )
    .expect("query")
    .expect("shown");
    let reader = player(&mut conn);
    let after = read(&mut conn, t.world_id, page, &body, &reader, false);
    assert!(
        after.contains(&format!("/actor/{}/view", t.ogre_actor)),
        "{after}"
    );
}
