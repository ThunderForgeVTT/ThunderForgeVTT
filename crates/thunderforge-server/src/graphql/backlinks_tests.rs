//! Spec 105 T063: backlinks from every kind, and who touches what, in the
//! reader's view.

use sqlx::PgConnection;
use uuid::Uuid;

use super::{LinkKind, appearing_pg, backlinks_pg};
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::{FightTable, OGRE_NAME, table};
use crate::markdown::links::{LinkReader, LinkSource, LinkTarget, save_links_pg};
use crate::test_support::try_test_connection;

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

#[tokio::test]
async fn backlinks_come_from_every_kind_and_skip_what_the_reader_may_not_see() {
    let state = crate::test_support::test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let target = entry(&mut conn, t.world_id, t.gm, "Ravenhold", false).await;
    let open = entry(&mut conn, t.world_id, t.gm, "Atlas", false).await;
    let secret = entry(&mut conn, t.world_id, t.gm, "Plots", true).await;
    let gm = Viewer::caller(t.gm, false);
    for source in [open, secret] {
        save_links_pg(
            &mut conn,
            t.world_id,
            LinkSource::LoreEntry(source),
            "[[Ravenhold]]",
            gm,
        )
        .await
        .expect("save");
    }
    save_links_pg(
        &mut conn,
        t.world_id,
        LinkSource::Actor(t.aria_actor),
        "From [[Ravenhold]].",
        gm,
    )
    .await
    .expect("save");
    save_links_pg(
        &mut conn,
        t.world_id,
        LinkSource::Scene(t.scene_id),
        "Near [[Ravenhold]].",
        gm,
    )
    .await
    .expect("save");

    let all = backlinks_pg(
        &mut conn,
        t.world_id,
        LinkTarget::LoreEntry(target),
        &LinkReader::game_master(),
    )
    .await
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

    let player = LinkReader::for_viewer_pg(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .await
        .expect("reader");
    let seen = backlinks_pg(
        &mut conn,
        t.world_id,
        LinkTarget::LoreEntry(target),
        &player,
    )
    .await
    .expect("backlinks");
    assert!(
        seen.iter().all(|b| b.id != secret && b.title != "Plots"),
        "{seen:?}"
    );
    assert!(seen.iter().any(|b| b.id == open));

    // Saving again replaces, never adds.
    save_links_pg(
        &mut conn,
        t.world_id,
        LinkSource::LoreEntry(open),
        "nothing now",
        gm,
    )
    .await
    .expect("save");
    let after = backlinks_pg(
        &mut conn,
        t.world_id,
        LinkTarget::LoreEntry(target),
        &LinkReader::game_master(),
    )
    .await
    .expect("backlinks");
    assert!(after.iter().all(|b| b.id != open), "{after:?}");
}

#[tokio::test]
async fn a_hidden_npc_does_not_appear_in_a_scene_for_a_player() {
    let state = crate::test_support::test_app_state();
    let t = fight_table();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    let gm = appearing_pg(
        &mut conn,
        t.world_id,
        t.scene_id,
        &LinkReader::game_master(),
    )
    .await
    .expect("appearing");
    assert!(gm.iter().any(|b| b.title == OGRE_NAME), "{gm:?}");
    assert!(gm.iter().any(|b| b.id == t.aria_actor));

    let player = LinkReader::for_viewer_pg(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .await
        .expect("reader");
    let seen = appearing_pg(&mut conn, t.world_id, t.scene_id, &player)
        .await
        .expect("appearing");
    assert!(seen.iter().all(|b| b.title != OGRE_NAME), "{seen:?}");
    assert!(seen.iter().any(|b| b.id == t.aria_actor));
}
