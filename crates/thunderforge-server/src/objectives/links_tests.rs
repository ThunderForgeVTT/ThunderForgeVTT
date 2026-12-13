//! Spec 106 US7: objectives join the links. Their text links resolve and
//! are stored; they appear on what they link to, and on their giver's and
//! place's pages, only for readers who may see them.

use crate::auth::reveals::RevealTarget;
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::table;
use crate::graphql::backlinks::{LinkKind, backlinks_sync};
use crate::graphql::reveals::reveal_sync;
use crate::markdown::links::{LinkReader, LinkTarget, resolve_title};
use crate::objectives::store::{self, ObjectiveDraft, TaskDraft};
use crate::test_support::test_app_state;

#[test]
fn an_objective_links_out_and_is_linked_to_once_shown() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn);
    let o = store::create(
        &mut conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Clear the chapel".into(),
            body: "Ask [[Aria]] about it.".into(),
            giver_actor_id: Some(t.goblin_actor),
            ..Default::default()
        },
    )
    .expect("objective")
    .id;
    store::add_task(
        &mut conn,
        o,
        t.gm,
        TaskDraft {
            title: "Find the relic".into(),
            body: "Bring it to [[Grukk the Ogre]].".into(),
            hidden: true,
            ..Default::default()
        },
    )
    .expect("task");

    let gm = LinkReader::game_master();
    let player = LinkReader::for_viewer(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .expect("reader");

    // Its text's link and its giver both reach the Game Master.
    let to_aria = backlinks_sync(&mut conn, t.world_id, LinkTarget::Actor(t.aria_actor), &gm)
        .expect("backlinks");
    assert!(
        to_aria
            .iter()
            .any(|b| b.kind == LinkKind::Objective && b.id == o)
    );
    let to_goblin = backlinks_sync(
        &mut conn,
        t.world_id,
        LinkTarget::Actor(t.goblin_actor),
        &gm,
    )
    .expect("backlinks");
    assert!(to_goblin.iter().any(|b| b.id == o), "the giver's page");

    // Hidden from a player until shown.
    let unseen = backlinks_sync(
        &mut conn,
        t.world_id,
        LinkTarget::Actor(t.aria_actor),
        &player,
    )
    .expect("backlinks");
    assert!(unseen.iter().all(|b| b.kind != LinkKind::Objective));
    assert_eq!(
        resolve_title(&mut conn, t.world_id, "clear the chapel", &player).expect("resolve"),
        None
    );
    assert_eq!(
        resolve_title(&mut conn, t.world_id, "clear the chapel", &gm).expect("resolve"),
        Some(LinkTarget::Objective(o))
    );

    reveal_sync(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &[])
        .expect("db")
        .expect("shown");
    let player = LinkReader::for_viewer(&mut conn, Viewer::caller(t.player, false), t.world_id)
        .expect("reader");
    let seen = backlinks_sync(
        &mut conn,
        t.world_id,
        LinkTarget::Actor(t.aria_actor),
        &player,
    )
    .expect("backlinks");
    assert!(
        seen.iter()
            .any(|b| b.id == o && b.href.ends_with(&format!("/objectives/{o}")))
    );

    // A hidden sub-task's link stays the Game Master's.
    let ogre = backlinks_sync(
        &mut conn,
        t.world_id,
        LinkTarget::Actor(t.ogre_actor),
        &player,
    )
    .expect("backlinks");
    assert!(ogre.iter().all(|b| b.kind != LinkKind::Objective));
    let ogre = backlinks_sync(&mut conn, t.world_id, LinkTarget::Actor(t.ogre_actor), &gm)
        .expect("backlinks");
    assert!(ogre.iter().any(|b| b.id == o));
}
