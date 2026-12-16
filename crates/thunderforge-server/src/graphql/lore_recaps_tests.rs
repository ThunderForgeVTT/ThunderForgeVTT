//! Spec 108 US5 (T047): session recaps and the last session an entry came
//! up in.

use super::*;
use crate::schema::world_lore_entries;
use crate::test_support::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    try_test_connection,
};

struct Table {
    gm: Viewer,
    player: Viewer,
    world: Uuid,
}

fn table(conn: &mut PgConnection) -> Table {
    let gm = insert_test_user(conn);
    let player = insert_test_user(conn);
    let world = insert_test_world(conn, gm);
    insert_test_world_member(conn, world, gm, "Owner");
    insert_test_world_member(conn, world, player, "Player");
    Table {
        gm: Viewer::caller(gm, false),
        player: Viewer::caller(player, false),
        world,
    }
}

fn entry(conn: &mut PgConnection, t: &Table, title: &str) -> Uuid {
    let id = insert_test_lore_entry(conn, t.world, t.gm.user_id);
    diesel::update(world_lore_entries::table.find(id))
        .set(world_lore_entries::title.eq(title))
        .execute(conn)
        .unwrap();
    id
}

fn last(conn: &mut PgConnection, entry: Uuid) -> Option<i32> {
    last_came_up_in_sync(conn, entry).unwrap().map(|r| r.number)
}

#[test]
fn recaps_are_the_game_masters_numbered_in_order_and_hold_no_secrets() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let create = |conn: &mut PgConnection, v: &Viewer, title: &str, body: &str| {
        create_session_recap_sync(conn, v, t.world, title, body, None)
    };
    assert!(create(&mut conn, &t.player, "Session one", "").is_err());
    assert!(create(&mut conn, &t.gm, "   ", "").is_err());
    assert!(
        create(
            &mut conn,
            &t.gm,
            "Session one",
            ":::secret ab12cd\nShh.\n:::\n"
        )
        .is_err(),
        "every member reads a recap"
    );
    let one = create(&mut conn, &t.gm, " Into the crypt ", "").unwrap();
    let two = create(&mut conn, &t.gm, "Out again", "").unwrap();
    assert_eq!((one.number, one.title.as_str()), (1, "Into the crypt"));
    assert_eq!(two.number, 2);

    assert!(delete_session_recap_sync(&mut conn, &t.player, one.id).is_err());
    assert!(delete_session_recap_sync(&mut conn, &t.gm, one.id).unwrap());
    let three = create(&mut conn, &t.gm, "Back down", "").unwrap();
    assert_eq!(three.number, 3, "a number is the session's, kept");
    let listed: Vec<i32> = world_session_recaps_sync(&mut conn, t.world)
        .unwrap()
        .iter()
        .map(|r| r.number)
        .collect();
    assert_eq!(listed, [3, 2], "the latest first");
}

#[test]
fn an_entry_knows_the_last_session_it_came_up_in() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let hesk = entry(&mut conn, &t, "Mother Hesk");
    let cauldron = entry(&mut conn, &t, "The Cracked Cauldron");
    assert_eq!(last(&mut conn, hesk), None);

    let one = create_session_recap_sync(
        &mut conn,
        &t.gm,
        t.world,
        "Session one",
        "We drank at [[The Cracked Cauldron]] and met [[Mother Hesk]].",
        None,
    )
    .unwrap();
    let two = create_session_recap_sync(
        &mut conn,
        &t.gm,
        t.world,
        "Session two",
        "[[Mother Hesk]] called in the tab.",
        None,
    )
    .unwrap();
    assert_eq!(last(&mut conn, hesk), Some(2));
    assert_eq!(last(&mut conn, cauldron), Some(1));

    // Rewritten without her, the second session no longer names Hesk.
    assert!(update_session_recap_sync(&mut conn, &t.player, two.id, "x", "", None).is_err());
    update_session_recap_sync(&mut conn, &t.gm, two.id, "Session two", "We slept.", None).unwrap();
    assert_eq!(last(&mut conn, hesk), Some(1));

    // Deleted, its links go with it.
    delete_session_recap_sync(&mut conn, &t.gm, one.id).unwrap();
    assert_eq!(last(&mut conn, hesk), None);
    assert_eq!(last(&mut conn, cauldron), None);
}

/// The entry query a reader's page makes answers with its last session.
#[tokio::test]
async fn the_entry_page_reads_its_last_session() {
    use crate::graphql::queries::lore::LoreQuery;
    use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let hesk = entry(&mut conn, &t, "Mother Hesk");
    create_session_recap_sync(&mut conn, &t.gm, t.world, "One", "[[Mother Hesk]]", None).unwrap();
    let schema = Schema::build(LoreQuery, EmptyMutation, EmptySubscription)
        .data(crate::test_support::test_app_state())
        .data(crate::mcp::ai_tag::loader(
            crate::test_support::test_app_state(),
        ))
        .finish();
    let user = crate::auth_middleware::AuthenticatedUser {
        user_id: t.player.user_id,
        session_id: Uuid::new_v4(),
        expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "user".to_owned(),
        disabled: false,
    };
    let response = schema
        .execute(
            Request::new(
                "query($w: UUID!, $s: String!) { loreEntry(worldId: $w, slug: $s) { mapPin { x } lastCameUpIn { number title } } }",
            )
            .variables(async_graphql::Variables::from_json(
                serde_json::json!({ "w": t.world, "s": hesk.to_string() }),
            ))
            .data(user),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["loreEntry"]["lastCameUpIn"]["number"], 1, "{data}");
}
