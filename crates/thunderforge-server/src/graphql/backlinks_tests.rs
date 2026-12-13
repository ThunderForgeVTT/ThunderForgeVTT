//! Spec 105 T063: backlinks from every kind, and who touches what, in the
//! reader's view.

use diesel::prelude::*;
use uuid::Uuid;

use super::{LinkKind, appearing_sync, backlinks_sync};
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::{OGRE_NAME, table};
use crate::markdown::links::{LinkReader, LinkSource, LinkTarget, save_links};
use crate::schema::world_lore_entries;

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

#[test]
fn backlinks_come_from_every_kind_and_skip_what_the_reader_may_not_see() {
    let state = crate::test_support::test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let target = entry(&mut conn, t.world_id, t.gm, "Ravenhold", false);
    let open = entry(&mut conn, t.world_id, t.gm, "Atlas", false);
    let secret = entry(&mut conn, t.world_id, t.gm, "Plots", true);
    let gm = Viewer::caller(t.gm, false);
    for source in [open, secret] {
        save_links(
            &mut conn,
            t.world_id,
            LinkSource::LoreEntry(source),
            "[[Ravenhold]]",
            gm,
        )
        .expect("save");
    }
    save_links(
        &mut conn,
        t.world_id,
        LinkSource::Actor(t.aria_actor),
        "From [[Ravenhold]].",
        gm,
    )
    .expect("save");
    save_links(
        &mut conn,
        t.world_id,
        LinkSource::Scene(t.scene_id),
        "Near [[Ravenhold]].",
        gm,
    )
    .expect("save");

    let all = backlinks_sync(
        &mut conn,
        t.world_id,
        LinkTarget::LoreEntry(target),
        &LinkReader::game_master(),
    )
    .expect("backlinks");
    let kinds: Vec<LinkKind> = all.iter().map(|b| b.kind).collect();
    assert_eq!(
        kinds,
        vec![
            LinkKind::LoreEntry,
            LinkKind::LoreEntry,
            LinkKind::Actor,
            LinkKind::Scene
        ],
        "{all:?}"
    );

    let player = LinkReader::for_viewer(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .expect("reader");
    let seen = backlinks_sync(
        &mut conn,
        t.world_id,
        LinkTarget::LoreEntry(target),
        &player,
    )
    .expect("backlinks");
    assert!(
        seen.iter().all(|b| b.id != secret && b.title != "Plots"),
        "{seen:?}"
    );
    assert!(seen.iter().any(|b| b.id == open));

    // Saving again replaces, never adds.
    save_links(
        &mut conn,
        t.world_id,
        LinkSource::LoreEntry(open),
        "nothing now",
        gm,
    )
    .expect("save");
    let after = backlinks_sync(
        &mut conn,
        t.world_id,
        LinkTarget::LoreEntry(target),
        &LinkReader::game_master(),
    )
    .expect("backlinks");
    assert!(after.iter().all(|b| b.id != open), "{after:?}");
}

#[test]
fn a_hidden_npc_does_not_appear_in_a_scene_for_a_player() {
    let state = crate::test_support::test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let gm = appearing_sync(
        &mut conn,
        t.world_id,
        t.scene_id,
        &LinkReader::game_master(),
    )
    .expect("appearing");
    assert!(gm.iter().any(|b| b.title == OGRE_NAME), "{gm:?}");
    assert!(gm.iter().any(|b| b.id == t.aria_actor));

    let player = LinkReader::for_viewer(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .expect("reader");
    let seen = appearing_sync(&mut conn, t.world_id, t.scene_id, &player).expect("appearing");
    assert!(seen.iter().all(|b| b.title != OGRE_NAME), "{seen:?}");
    assert!(seen.iter().any(|b| b.id == t.aria_actor));
}
