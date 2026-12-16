//! Spec 105 (FR-018, T014): `World.sessionNotes` is the Game Master's own, and
//! answers `null` to anyone who does not run the world, including a Game
//! Master reading the world as a player. `playersRecap` is every member's.

use async_graphql::{Request, Variables};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::viewer::ViewAsRequest;
use crate::auth_middleware::AuthenticatedUser;
use crate::combat::fixtures::table;
use crate::test_support::{test_app_state, try_test_connection};

fn caller(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "User".to_string(),
        disabled: false,
    }
}

async fn read_notes(
    state: &crate::state::AppState,
    world_id: Uuid,
    user_id: Uuid,
    view_as: Option<Uuid>,
) -> Value {
    let request = Request::new("query($w: UUID!) { world(id: $w) { sessionNotes playersRecap } }")
        .variables(Variables::from_json(json!({ "w": world_id })))
        .data(caller(user_id))
        .data(ViewAsRequest(view_as));
    let response = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .finish()
    .execute(request)
    .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().expect("json")["world"].clone()
}

#[tokio::test]
async fn only_whoever_runs_the_world_reads_its_notes() {
    let state = test_app_state();
    // `combat::fixtures::table` is the combat area's, on a Diesel connection.
    let t = table(&mut try_test_connection().expect("connection"));
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    sqlx::query!(
        "UPDATE worlds SET session_notes = $2, players_recap = $3 WHERE id = $1",
        t.world_id,
        "The duke is the cultist.",
        "You reached the crypt.",
    )
    .execute(&mut *conn)
    .await
    .expect("notes");
    drop(conn);

    let gm = read_notes(&state, t.world_id, t.gm, None).await;
    assert_eq!(gm["sessionNotes"], "The duke is the cultist.");
    assert_eq!(gm["playersRecap"], "You reached the crypt.");

    let player = read_notes(&state, t.world_id, t.player, None).await;
    assert_eq!(player["sessionNotes"], Value::Null);
    assert_eq!(player["playersRecap"], "You reached the crypt.");

    let gm_as_player = read_notes(&state, t.world_id, t.gm, Some(t.player)).await;
    assert_eq!(gm_as_player["sessionNotes"], Value::Null);
    assert_eq!(gm_as_player["playersRecap"], "You reached the crypt.");
}
