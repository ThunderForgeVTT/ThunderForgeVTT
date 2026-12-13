//! Spec 105 T039: who may read a world's images.

use super::*;
use crate::test_support::*;

struct Table {
    member: Uuid,
    stranger: Uuid,
    images: [(&'static str, Uuid); 4],
}

fn table(conn: &mut PgConnection, link_previews: bool) -> Table {
    use crate::schema::{world_images, worlds};
    let gm = insert_test_user(conn);
    let member = insert_test_user(conn);
    let stranger = insert_test_user(conn);
    let world_id = insert_test_world(conn, gm);
    insert_test_world_member(conn, world_id, member, "Player");
    diesel::update(worlds::table.find(world_id))
        .set(worlds::link_previews.eq(link_previews))
        .execute(conn)
        .expect("set link previews");

    let images = ["icon", "header", "background", "map"].map(|role| {
        let id = Uuid::now_v7();
        diesel::insert_into(world_images::table)
            .values((
                world_images::id.eq(id),
                world_images::world_id.eq(world_id),
                world_images::role.eq(role),
                world_images::uploaded_by.eq(gm),
                world_images::content_type.eq("image/png"),
                world_images::byte_size.eq(10_i64),
                world_images::width.eq(1),
                world_images::height.eq(1),
            ))
            .execute(conn)
            .expect("insert image");
        (role, id)
    });
    Table {
        member,
        stranger,
        images,
    }
}

fn readable(conn: &mut PgConnection, caller: Option<(Uuid, bool)>, t: &Table) -> Vec<&'static str> {
    t.images
        .iter()
        .filter(|(_, id)| may_read_world_image(conn, caller, *id).expect("query"))
        .map(|(role, _)| *role)
        .collect()
}

#[test]
fn a_member_reads_every_image_and_a_stranger_none_while_previews_are_off() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn, false);

    assert_eq!(
        readable(&mut conn, Some((t.member, false)), &t),
        ["icon", "header", "background", "map"]
    );
    assert!(readable(&mut conn, Some((t.stranger, false)), &t).is_empty());
    assert!(readable(&mut conn, None, &t).is_empty());
    assert_eq!(readable(&mut conn, Some((t.stranger, true)), &t).len(), 4);
}

#[test]
fn with_previews_on_a_stranger_reads_the_icon_and_header_only() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn, true);

    assert_eq!(readable(&mut conn, None, &t), ["icon", "header"]);
    assert_eq!(
        readable(&mut conn, Some((t.stranger, false)), &t),
        ["icon", "header"]
    );
    assert_eq!(readable(&mut conn, Some((t.member, false)), &t).len(), 4);
}

#[test]
fn an_unknown_image_is_not_readable() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let t = table(&mut conn, true);
    assert!(
        !may_read_world_image(&mut conn, Some((t.member, false)), Uuid::now_v7()).expect("query")
    );
}
