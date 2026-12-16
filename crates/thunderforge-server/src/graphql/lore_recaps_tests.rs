//! Spec 108 US5 (T047): session recaps and the last session an entry came
//! up in.

use super::*;
use crate::test_support::pg::{
    TestDb, insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};

struct Table {
    gm: Viewer,
    player: Viewer,
    world: Uuid,
}

fn table(db: &mut TestDb) -> Table {
    let gm = insert_test_user(db);
    let player = insert_test_user(db);
    let world = insert_test_world(db, gm);
    insert_test_world_member(db, world, gm, "Owner");
    insert_test_world_member(db, world, player, "Player");
    Table {
        gm: Viewer::caller(gm, false),
        player: Viewer::caller(player, false),
        world,
    }
}

async fn entry(conn: &mut PgConnection, t: &Table, title: &str) -> Uuid {
    let id = insert_test_lore_entry(&mut test_db(), t.world, t.gm.user_id);
    sqlx::query!(
        "UPDATE world_lore_entries SET title = $2 WHERE id = $1",
        id,
        title
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    id
}

async fn last(conn: &mut PgConnection, entry: Uuid) -> Option<i32> {
    last_came_up_in_pg(conn, entry)
        .await
        .unwrap()
        .map(|r| r.number)
}

async fn connection() -> sqlx::pool::PoolConnection<sqlx::Postgres> {
    let state = crate::test_support::test_app_state();
    crate::db::acquire(&state.pg)
        .await
        .expect("the test database")
}

async fn create(
    conn: &mut PgConnection,
    t: &Table,
    v: &Viewer,
    title: &str,
    body: &str,
) -> GraphQLResult<SessionRecap> {
    create_session_recap_pg(conn, v, t.world, title, body, None).await
}

#[tokio::test]
async fn recaps_are_the_game_masters_numbered_in_order_and_hold_no_secrets() {
    let t = table(&mut test_db());
    let mut conn = connection().await;
    assert!(
        create(&mut conn, &t, &t.player, "Session one", "")
            .await
            .is_err()
    );
    assert!(create(&mut conn, &t, &t.gm, "   ", "").await.is_err());
    assert!(
        create(
            &mut conn,
            &t,
            &t.gm,
            "Session one",
            ":::secret ab12cd\nShh.\n:::\n"
        )
        .await
        .is_err(),
        "every member reads a recap"
    );
    let one = create(&mut conn, &t, &t.gm, " Into the crypt ", "")
        .await
        .unwrap();
    let two = create(&mut conn, &t, &t.gm, "Out again", "").await.unwrap();
    assert_eq!((one.number, one.title.as_str()), (1, "Into the crypt"));
    assert_eq!(two.number, 2);

    assert!(
        delete_session_recap_pg(&mut conn, &t.player, one.id)
            .await
            .is_err()
    );
    assert!(
        delete_session_recap_pg(&mut conn, &t.gm, one.id)
            .await
            .unwrap()
    );
    let three = create(&mut conn, &t, &t.gm, "Back down", "").await.unwrap();
    assert_eq!(three.number, 3, "a number is the session's, kept");
    let listed: Vec<i32> = world_session_recaps_pg(&mut conn, t.world)
        .await
        .unwrap()
        .iter()
        .map(|r| r.number)
        .collect();
    assert_eq!(listed, [3, 2], "the latest first");
}

#[tokio::test]
async fn an_entry_knows_the_last_session_it_came_up_in() {
    let t = table(&mut test_db());
    let mut conn = connection().await;
    let hesk = entry(&mut conn, &t, "Mother Hesk").await;
    let cauldron = entry(&mut conn, &t, "The Cracked Cauldron").await;
    assert_eq!(last(&mut conn, hesk).await, None);

    let one = create_session_recap_pg(
        &mut conn,
        &t.gm,
        t.world,
        "Session one",
        "We drank at [[The Cracked Cauldron]] and met [[Mother Hesk]].",
        None,
    )
    .await
    .unwrap();
    let two = create_session_recap_pg(
        &mut conn,
        &t.gm,
        t.world,
        "Session two",
        "[[Mother Hesk]] called in the tab.",
        None,
    )
    .await
    .unwrap();
    assert_eq!(last(&mut conn, hesk).await, Some(2));
    assert_eq!(last(&mut conn, cauldron).await, Some(1));

    // Rewritten without her, the second session no longer names Hesk.
    assert!(
        update_session_recap_pg(&mut conn, &t.player, two.id, "x", "", None)
            .await
            .is_err()
    );
    update_session_recap_pg(&mut conn, &t.gm, two.id, "Session two", "We slept.", None)
        .await
        .unwrap();
    assert_eq!(last(&mut conn, hesk).await, Some(1));

    // Deleted, its links go with it.
    delete_session_recap_pg(&mut conn, &t.gm, one.id)
        .await
        .unwrap();
    assert_eq!(last(&mut conn, hesk).await, None);
    assert_eq!(last(&mut conn, cauldron).await, None);
}

/// The entry query a reader's page makes answers with its last session.
#[tokio::test]
async fn the_entry_page_reads_its_last_session() {
    use crate::graphql::queries::lore::LoreQuery;
    use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
    let t = table(&mut test_db());
    let mut conn = connection().await;
    let hesk = entry(&mut conn, &t, "Mother Hesk").await;
    create_session_recap_pg(&mut conn, &t.gm, t.world, "One", "[[Mother Hesk]]", None)
        .await
        .unwrap();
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
