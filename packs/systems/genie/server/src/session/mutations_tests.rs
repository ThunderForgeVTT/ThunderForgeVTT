use super::*;
pub(super) use crate::session::test_fixtures::{insert_test_actor, insert_test_item, stock_item};
pub(super) use thunderforge_server::test_support::pg::{
    insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use thunderforge_server::test_support::test_app_state;

/// A connection from the state's pool, for the helpers under test.
async fn pg(state: &AppState) -> sqlx::pool::PoolConnection<sqlx::Postgres> {
    state
        .pg
        .acquire()
        .await
        .expect("a test database connection")
}

async fn setup_active_session(state: &AppState) -> (Uuid, Uuid, Uuid, Uuid) {
    // Returns (world_id, owner_id/gm, player_id, session_id)
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let player_id = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");

    let session = start_genie_session_impl(
        state,
        owner_id,
        false,
        StartGenieSessionInput {
            world_id,
            doom_clock_max: 4,
        },
    )
    .await
    .expect("GM should be able to start a session");

    (world_id, owner_id, player_id, session.id)
}

#[path = "mutations_session_tests.rs"]
mod session;

#[path = "mutations_shop_tests.rs"]
mod shop;

#[path = "mutations_reward_tests.rs"]
mod rewards;
