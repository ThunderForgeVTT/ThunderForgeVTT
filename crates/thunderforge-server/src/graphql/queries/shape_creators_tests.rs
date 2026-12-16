//! `shapeCreators` (spec 082 US4): who drew on a scene, for the Game
//! Master's "clear a player's shapes" picker.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::graphql::mutations_shapes::tests::players_draw::{Table, data, draw, run, table};

const CREATORS: &str = r#"query ($scene: UUID!) {
    shapeCreators(sceneId: $scene) { userId displayName isMember shapeCount }
}"#;

async fn username(t: &Table, user: Uuid) -> String {
    sqlx::query_scalar!("SELECT username FROM users WHERE id = $1", user)
        .fetch_one(&t.state.pg)
        .await
        .unwrap()
}

async fn leave(t: &Table, user: Uuid) {
    sqlx::query!(
        "DELETE FROM world_members WHERE world_id = $1 AND user_id = $2",
        t.world,
        user,
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
}

#[tokio::test]
async fn lists_each_player_who_drew_with_a_count_and_leaves_out_the_gm() {
    let t = table();
    draw(&t, t.owner, false).await;
    draw(&t, t.a, true).await;
    draw(&t, t.a, true).await;
    draw(&t, t.b, true).await;
    // B leaves the world; their drawing stays, and so do they in the list.
    leave(&t, t.b).await;

    let answer = data(
        run(
            &t.state,
            t.owner,
            false,
            CREATORS,
            json!({ "scene": t.scene }),
        )
        .await,
    );
    let mut expected = vec![
        json!({ "userId": t.a, "displayName": username(&t, t.a).await, "isMember": true, "shapeCount": 2 }),
        json!({ "userId": t.b, "displayName": username(&t, t.b).await, "isMember": false, "shapeCount": 1 }),
    ];
    expected.sort_by_key(|creator| creator["displayName"].as_str().unwrap().to_owned());
    assert_eq!(answer["shapeCreators"], Value::Array(expected));
}

#[tokio::test]
async fn a_player_is_refused() {
    let t = table();
    draw(&t, t.a, true).await;

    let refused = run(&t.state, t.a, false, CREATORS, json!({ "scene": t.scene })).await;
    assert!(!refused.errors.is_empty(), "a player read the creators");
}

/// A world's creator has no `world_members` row (`create_world` does not
/// write one; `require_world_member` falls back to `worlds.created_by`), and
/// is still the one who runs it, not a player who left.
#[tokio::test]
async fn leaves_out_the_worlds_creator_with_no_member_row() {
    let t = table();
    draw(&t, t.owner, false).await;
    draw(&t, t.a, true).await;
    leave(&t, t.owner).await;

    let answer = data(
        run(
            &t.state,
            t.owner,
            false,
            CREATORS,
            json!({ "scene": t.scene }),
        )
        .await,
    );
    assert_eq!(
        answer["shapeCreators"],
        json!([{ "userId": t.a, "displayName": username(&t, t.a).await, "isMember": true, "shapeCount": 1 }])
    );
}
