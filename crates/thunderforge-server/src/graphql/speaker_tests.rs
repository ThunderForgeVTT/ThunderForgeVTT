//! Spec 103 T004: who may speak as which token (research R4), and what a
//! player reads of a hidden token's name (R5).

use super::*;
use crate::combat::fixtures::OGRE_NAME;
use crate::combat::fixtures::pg::*;
use crate::test_support::pg::{
    insert_test_scene_named, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::test_app_state;

fn refused(result: GraphQLResult<(Uuid, String)>) -> bool {
    match result {
        Ok(_) => false,
        Err(e) => {
            e.message == REFUSED
                && e.extensions
                    .as_ref()
                    .and_then(|x| x.get("code"))
                    .is_some_and(|code| code == &async_graphql::Value::from("FORBIDDEN"))
        }
    }
}

#[tokio::test]
async fn the_gm_may_speak_as_any_token_of_the_world() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let mut conn = state.pg.acquire().await.expect("conn");
    for token in [t.aria, t.goblin, t.ogre] {
        let (id, _) =
            resolve_speaker_pg(&mut conn, t.world_id, Some(t.scene_id), t.gm, false, token)
                .await
                .expect("the GM speaks as anyone");
        assert_eq!(id, token);
    }
    let (_, name) = resolve_speaker_pg(&mut conn, t.world_id, None, t.gm, false, t.ogre)
        .await
        .expect("no scene given");
    assert_eq!(name, OGRE_NAME, "the stored label is the real name");
}

#[tokio::test]
async fn a_player_speaks_only_as_a_token_they_may_move() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let mut conn = state.pg.acquire().await.expect("conn");
    let (id, name) = resolve_speaker_pg(
        &mut conn,
        t.world_id,
        Some(t.scene_id),
        t.player,
        false,
        t.aria,
    )
    .await
    .expect("Aria is the player's");
    assert_eq!((id, name.as_str()), (t.aria, "Aria"));

    assert!(refused(
        resolve_speaker_pg(
            &mut conn,
            t.world_id,
            Some(t.scene_id),
            t.player,
            false,
            t.goblin
        )
        .await
    ));
    assert!(refused(
        resolve_speaker_pg(
            &mut conn,
            t.world_id,
            Some(t.scene_id),
            t.stranger,
            false,
            t.aria
        )
        .await
    ));
}

#[tokio::test]
async fn a_token_of_another_world_or_off_the_scene_is_refused() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let mut conn = state.pg.acquire().await.expect("conn");

    let other_scene = insert_test_scene_named(&mut db, t.world_id, t.gm, "The Other Room");
    assert!(refused(
        resolve_speaker_pg(
            &mut conn,
            t.world_id,
            Some(other_scene),
            t.player,
            false,
            t.aria
        )
        .await
    ));
    assert!(refused(
        resolve_speaker_pg(
            &mut conn,
            t.world_id,
            Some(other_scene),
            t.gm,
            false,
            t.aria
        )
        .await
    ));

    let elsewhere_gm = insert_test_user(&mut db);
    let elsewhere = insert_test_world(&mut db, elsewhere_gm);
    assert!(refused(
        resolve_speaker_pg(&mut conn, elsewhere, None, elsewhere_gm, false, t.aria).await
    ));
}

#[tokio::test]
async fn a_missing_token_is_refused_like_a_forbidden_one() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let mut conn = state.pg.acquire().await.expect("conn");
    assert!(refused(
        resolve_speaker_pg(&mut conn, t.world_id, None, t.gm, false, Uuid::now_v7()).await
    ));
}

#[tokio::test]
async fn a_player_reads_someone_where_the_name_is_hidden() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let mut conn = state.pg.acquire().await.expect("conn");
    let ogre = Some(OGRE_NAME.to_string());

    // The ogre is a hidden NPC until the GM shows it (owner decision 2026-09-15).
    assert_eq!(
        speaker_label_for_pg(&mut conn, true, Some(t.ogre), ogre.clone())
            .await
            .unwrap(),
        ogre
    );
    assert_eq!(
        speaker_label_for_pg(&mut conn, false, Some(t.ogre), ogre.clone())
            .await
            .unwrap(),
        Some(SOMEONE.to_string())
    );
    show_npcs(&mut db, &t);
    assert_eq!(
        speaker_label_for_pg(&mut conn, false, Some(t.ogre), ogre.clone())
            .await
            .unwrap(),
        ogre
    );

    // A token since deleted keeps its line, nameless to players.
    assert_eq!(
        speaker_label_for_pg(&mut conn, false, None, ogre.clone())
            .await
            .unwrap(),
        Some(SOMEONE.to_string())
    );
    // Said as the author: no speaker at all.
    assert_eq!(
        speaker_label_for_pg(&mut conn, false, None, None)
            .await
            .unwrap(),
        None
    );
}
