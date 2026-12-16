use super::*;
use crate::test_support::pg::{
    TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;

struct Table {
    owner_id: Uuid,
    world_id: Uuid,
    scene_id: Uuid,
}

fn table(db: &mut TestDb) -> Table {
    let owner_id = insert_test_user(db);
    let world_id = insert_test_world(db, owner_id);
    let scene_id = insert_test_scene(db, world_id, owner_id);
    Table {
        owner_id,
        world_id,
        scene_id,
    }
}

fn player(db: &mut TestDb, world_id: Uuid) -> Uuid {
    let id = insert_test_user(db);
    insert_test_world_member(db, world_id, id, "Player");
    id
}

async fn authority(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    scene_id: Uuid,
    created_by: Option<Uuid>,
) -> ShapeAuthority {
    shape_authority_pg(conn, user_id, false, scene_id, created_by)
        .await
        .expect("authority")
}

#[tokio::test]
async fn a_dm_may_write_any_shape() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let gm_id = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world_id, gm_id, "GM");
    let player_id = player(&mut db, t.world_id);
    let mut conn = state.pg.acquire().await.unwrap();

    for caller in [t.owner_id, gm_id] {
        assert_eq!(
            authority(&mut conn, caller, t.scene_id, None).await,
            ShapeAuthority::Dm
        );
        assert_eq!(
            authority(&mut conn, caller, t.scene_id, Some(player_id)).await,
            ShapeAuthority::Dm
        );
    }
}

#[tokio::test]
async fn a_player_may_create_and_write_their_own() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let player_id = player(&mut db, t.world_id);
    let mut conn = state.pg.acquire().await.unwrap();

    assert_eq!(
        authority(&mut conn, player_id, t.scene_id, None).await,
        ShapeAuthority::Creator
    );
    assert_eq!(
        authority(&mut conn, player_id, t.scene_id, Some(player_id)).await,
        ShapeAuthority::Creator
    );
}

#[tokio::test]
async fn a_player_may_not_write_anothers_shape() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let a = player(&mut db, t.world_id);
    let b = player(&mut db, t.world_id);
    let mut conn = state.pg.acquire().await.unwrap();

    assert_eq!(
        authority(&mut conn, a, t.scene_id, Some(b)).await,
        ShapeAuthority::None
    );
    assert_eq!(
        authority(&mut conn, a, t.scene_id, Some(t.owner_id)).await,
        ShapeAuthority::None
    );
}

#[tokio::test]
async fn a_revoked_creator_may_write_nothing() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let player_id = player(&mut db, t.world_id);
    let mut conn = state.pg.acquire().await.unwrap();
    let member_id = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        t.world_id,
        player_id,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_authoring_tool_revocations (world_member_id, tool, revoked_by)
         VALUES ($1, $2, $3)",
        member_id,
        "shapes",
        Some(t.owner_id),
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    assert_eq!(
        authority(&mut conn, player_id, t.scene_id, None).await,
        ShapeAuthority::None
    );
    assert_eq!(
        authority(&mut conn, player_id, t.scene_id, Some(player_id)).await,
        ShapeAuthority::None
    );
}

#[tokio::test]
async fn a_non_member_may_write_nothing() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let stranger = insert_test_user(&mut db);
    let mut conn = state.pg.acquire().await.unwrap();

    assert_eq!(
        authority(&mut conn, stranger, t.scene_id, None).await,
        ShapeAuthority::None
    );
    assert_eq!(
        authority(&mut conn, stranger, t.scene_id, Some(stranger)).await,
        ShapeAuthority::None
    );
}

#[tokio::test]
async fn a_site_admin_writes_as_a_dm_and_a_missing_scene_as_nobody() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let admin = insert_test_user(&mut db);
    let mut conn = state.pg.acquire().await.unwrap();

    assert_eq!(
        shape_authority_pg(&mut conn, admin, true, t.scene_id, None)
            .await
            .unwrap(),
        ShapeAuthority::Dm
    );
    assert_eq!(
        shape_authority_pg(&mut conn, t.owner_id, false, Uuid::now_v7(), None)
            .await
            .unwrap(),
        ShapeAuthority::None
    );
}
