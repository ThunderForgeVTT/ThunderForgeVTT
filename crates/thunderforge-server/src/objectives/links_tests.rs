//! Spec 106 US7: objectives join the links. Their text links resolve and
//! are stored; they appear on what they link to, and on their giver's and
//! place's pages, only for readers who may see them.
//!
//! Spec 109: the objectives are written through sqlx. The link reads
//! (`backlinks_sync`, `resolve_title`, `LinkReader::for_viewer`) are area
//! C's and still Diesel, so they run on a Diesel connection of their own
//! (TODO(109): their twins).

use crate::auth::reveals::RevealTarget;
use crate::auth::viewer::Viewer;
use crate::combat::fixtures::pg::table;
use crate::graphql::backlinks::{GraphQLBacklink, LinkKind, backlinks_sync};
use crate::graphql::reveals::reveal;
use crate::markdown::links::{LinkReader, LinkTarget, resolve_title};
use crate::objectives::store::{self, ObjectiveDraft, TaskDraft};
use crate::test_support::pg::test_db;
use crate::test_support::test_app_state;

/// `f` on a Diesel connection of its own, off the runtime.
async fn diesel<T: Send + 'static>(
    f: impl FnOnce(&mut diesel::PgConnection) -> T + Send + 'static,
) -> T {
    tokio::task::spawn_blocking(move || {
        let mut conn = test_app_state().db_pool.get().expect("connection");
        f(&mut conn)
    })
    .await
    .expect("join")
}

async fn backlinks(
    world_id: uuid::Uuid,
    target: LinkTarget,
    reader: Option<Viewer>,
) -> Vec<GraphQLBacklink> {
    diesel(move |conn| {
        let reader = match reader {
            Some(viewer) => LinkReader::for_viewer(conn, viewer, world_id).expect("reader"),
            None => LinkReader::game_master(),
        };
        backlinks_sync(conn, world_id, target, &reader).expect("backlinks")
    })
    .await
}

#[tokio::test]
async fn an_objective_links_out_and_is_linked_to_once_shown() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut test_db());
    let o = store::create_pg(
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
    .await
    .expect("objective")
    .id;
    store::add_task_pg(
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
    .await
    .expect("task");

    let gm = None;
    let player = Some(Viewer::caller(t.player, false));

    // Its text's link and its giver both reach the Game Master.
    let to_aria = backlinks(t.world_id, LinkTarget::Actor(t.aria_actor), gm).await;
    assert!(
        to_aria
            .iter()
            .any(|b| b.kind == LinkKind::Objective && b.id == o)
    );
    let to_goblin = backlinks(t.world_id, LinkTarget::Actor(t.goblin_actor), gm).await;
    assert!(to_goblin.iter().any(|b| b.id == o), "the giver's page");

    // Hidden from a player until shown.
    let unseen = backlinks(t.world_id, LinkTarget::Actor(t.aria_actor), player).await;
    assert!(unseen.iter().all(|b| b.kind != LinkKind::Objective));
    let (world_id, user) = (t.world_id, t.player);
    let (as_player, as_gm) = diesel(move |conn| {
        let player =
            LinkReader::for_viewer(conn, Viewer::caller(user, false), world_id).expect("reader");
        (
            resolve_title(conn, world_id, "clear the chapel", &player).expect("resolve"),
            resolve_title(
                conn,
                world_id,
                "clear the chapel",
                &LinkReader::game_master(),
            )
            .expect("resolve"),
        )
    })
    .await;
    assert_eq!(as_player, None);
    assert_eq!(as_gm, Some(LinkTarget::Objective(o)));

    reveal(&mut conn, t.world_id, t.gm, RevealTarget::Objective, o, &[])
        .await
        .expect("db")
        .expect("shown");
    let seen = backlinks(t.world_id, LinkTarget::Actor(t.aria_actor), player).await;
    assert!(
        seen.iter()
            .any(|b| b.id == o && b.href.ends_with(&format!("/objectives/{o}")))
    );

    // A hidden sub-task's link stays the Game Master's.
    let ogre = backlinks(t.world_id, LinkTarget::Actor(t.ogre_actor), player).await;
    assert!(ogre.iter().all(|b| b.kind != LinkKind::Objective));
    let ogre = backlinks(t.world_id, LinkTarget::Actor(t.ogre_actor), gm).await;
    assert!(ogre.iter().any(|b| b.id == o));
}
