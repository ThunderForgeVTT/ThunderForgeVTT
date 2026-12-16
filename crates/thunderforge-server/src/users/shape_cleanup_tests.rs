//! Deleting the account of a player who drew in somebody else's world
//! (spec 082 R9): their drawings go with them, and the board is told.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::graphql::mutations_shapes::tests::players_draw::{draw, table};
use crate::users::delete_user_data_on_pg;
use crate::world_events::EVENT_CODE_SHAPE_CHANGED;

#[tokio::test]
async fn a_player_who_drew_deletes_their_account_and_their_drawings_go() {
    let t = table();
    let gm_shape = draw(&t, t.owner, true).await;
    let mut theirs = vec![draw(&t, t.a, true).await, draw(&t, t.a, true).await];
    let b_shape = draw(&t, t.b, true).await;
    let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
    // A shape they only edited, back when somebody could.
    sqlx::query!(
        "UPDATE shapes SET updated_by = $1 WHERE shape_id = $2",
        t.a,
        gm_shape,
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    let summary = delete_user_data_on_pg(&mut conn, t.a)
        .await
        .expect("the deletion succeeds");
    assert_eq!(summary.users_deleted, 1);
    assert_eq!(summary.shapes_deleted, 2);

    let left: Vec<(Uuid, Uuid, Uuid)> = sqlx::query!(
        "SELECT shape_id, created_by, updated_by FROM shapes
         WHERE scene_id = $1
         ORDER BY shape_id",
        t.scene,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.shape_id, r.created_by, r.updated_by))
    .collect();
    let mut expected = vec![(gm_shape, t.owner, t.owner), (b_shape, t.b, t.b)];
    expected.sort();
    assert_eq!(
        left, expected,
        "the edited shape keeps its creator as editor"
    );

    let told: Vec<(Option<Value>, Uuid)> = sqlx::query!(
        "SELECT token_event, created_by FROM world_events
         WHERE world_id = $1 AND event_code = $2
         ORDER BY id",
        t.world,
        EVENT_CODE_SHAPE_CHANGED,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.token_event, r.created_by))
    .collect();
    let mut deleted: Vec<Uuid> = told
        .iter()
        .filter(|(payload, _)| payload.as_ref().unwrap()["action"] == json!("deleted"))
        .map(|(payload, by)| {
            assert_eq!(*by, t.owner, "told by the world's owner");
            payload.as_ref().unwrap()["shape_id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect();
    deleted.sort();
    theirs.sort();
    assert_eq!(deleted, theirs, "one deleted event per drawing");
}

#[tokio::test]
async fn an_account_that_never_drew_deletes_nothing_of_anyone_elses() {
    let t = table();
    let gm_shape = draw(&t, t.owner, true).await;
    let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();

    let summary = delete_user_data_on_pg(&mut conn, t.b).await.unwrap();
    assert_eq!(summary.shapes_deleted, 0);
    let left: Vec<Uuid> =
        sqlx::query_scalar!("SELECT shape_id FROM shapes WHERE scene_id = $1", t.scene)
            .fetch_all(&mut *conn)
            .await
            .unwrap();
    assert_eq!(left, vec![gm_shape]);
}
