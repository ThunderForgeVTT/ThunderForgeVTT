//! Spec 046 T052: who controls a creature (research R7).

use super::*;
use crate::combat::fixtures::pg::*;
use crate::test_support::pg::test_db;
use crate::test_support::test_app_state;

async fn control(conn: &mut sqlx::PgConnection, token: Uuid) -> TokenControl {
    token_control_pg(conn, token)
        .await
        .expect("load")
        .expect("present")
}

#[tokio::test]
async fn a_token_is_controlled_by_its_owner_and_by_owners_of_its_actor() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let t = table(&mut test_db());
    let aria = control(&mut conn, t.aria).await;
    assert!(
        may_move_pg(&mut conn, t.player, false, &aria)
            .await
            .unwrap()
    );
    assert!(
        !may_move_pg(&mut conn, t.stranger, false, &aria)
            .await
            .unwrap()
    );
    assert_eq!(
        player_controllers_pg(&mut conn, &aria).await.unwrap(),
        vec![t.player]
    );

    // Owner on the actor makes the stranger a controller too.
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, created_at, updated_at)
         VALUES ($1, $2, $3, 'Owner', $4, $4)",
        Uuid::now_v7(),
        t.aria_actor,
        t.stranger,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("grant");
    assert!(
        may_move_pg(&mut conn, t.stranger, false, &aria)
            .await
            .unwrap()
    );
    let mut expected = vec![t.player, t.stranger];
    expected.sort();
    assert_eq!(
        player_controllers_pg(&mut conn, &aria).await.unwrap(),
        expected
    );
    assert!(
        controlled_tokens_in_scene_pg(&mut conn, t.stranger, t.scene_id)
            .await
            .unwrap()
            .contains(&t.aria)
    );
}

#[tokio::test]
async fn a_creature_no_player_controls_is_the_game_masters() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let t = table(&mut test_db());
    let goblin = control(&mut conn, t.goblin).await;
    assert!(
        player_controllers_pg(&mut conn, &goblin)
            .await
            .unwrap()
            .is_empty(),
        "owned by the Game Master, who is not a player controller"
    );
    assert!(
        may_act_for_pg(&mut conn, t.gm, false, &goblin)
            .await
            .unwrap()
    );
    let aria = control(&mut conn, t.aria).await;
    assert!(may_act_for_pg(&mut conn, t.gm, false, &aria).await.unwrap());
    assert!(
        !may_act_for_pg(&mut conn, t.player, false, &goblin)
            .await
            .unwrap()
    );
}
