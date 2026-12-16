//! Spec 105 T039: who may read a world's images.

use super::*;
use crate::test_support::pg::*;
use crate::test_support::test_app_state;

struct Table {
    member: Uuid,
    stranger: Uuid,
    images: [(&'static str, Uuid); 4],
}

async fn table(conn: &mut PgConnection, link_previews: bool) -> Table {
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let member = insert_test_user(&mut db);
    let stranger = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world_id, member, "Player");
    sqlx::query!(
        "UPDATE worlds SET link_previews = $2 WHERE id = $1",
        world_id,
        link_previews
    )
    .execute(&mut *conn)
    .await
    .expect("set link previews");

    let mut images = [("icon", Uuid::nil()); 4];
    for (slot, role) in images
        .iter_mut()
        .zip(["icon", "header", "background", "map"])
    {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_images
                 (id, world_id, role, uploaded_by, content_type, byte_size, width, height)
             VALUES ($1, $2, $3, $4, 'image/png', 10, 1, 1)",
            id,
            world_id,
            role,
            gm,
        )
        .execute(&mut *conn)
        .await
        .expect("insert image");
        *slot = (role, id);
    }
    Table {
        member,
        stranger,
        images,
    }
}

async fn readable(
    conn: &mut PgConnection,
    caller: Option<(Uuid, bool)>,
    t: &Table,
) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (role, id) in &t.images {
        if may_read_world_image(conn, caller, *id)
            .await
            .expect("query")
        {
            out.push(*role);
        }
    }
    out
}

#[tokio::test]
async fn a_member_reads_every_image_and_a_stranger_none_while_previews_are_off() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut conn, false).await;

    assert_eq!(
        readable(&mut conn, Some((t.member, false)), &t).await,
        ["icon", "header", "background", "map"]
    );
    assert!(
        readable(&mut conn, Some((t.stranger, false)), &t)
            .await
            .is_empty()
    );
    assert!(readable(&mut conn, None, &t).await.is_empty());
    assert_eq!(
        readable(&mut conn, Some((t.stranger, true)), &t)
            .await
            .len(),
        4
    );
}

#[tokio::test]
async fn with_previews_on_a_stranger_reads_the_icon_and_header_only() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut conn, true).await;

    assert_eq!(readable(&mut conn, None, &t).await, ["icon", "header"]);
    assert_eq!(
        readable(&mut conn, Some((t.stranger, false)), &t).await,
        ["icon", "header"]
    );
    assert_eq!(
        readable(&mut conn, Some((t.member, false)), &t).await.len(),
        4
    );
}

#[tokio::test]
async fn an_unknown_image_is_not_readable() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("connection");
    let t = table(&mut conn, true).await;
    assert!(
        !may_read_world_image(&mut conn, Some((t.member, false)), Uuid::now_v7())
            .await
            .expect("query")
    );
}
