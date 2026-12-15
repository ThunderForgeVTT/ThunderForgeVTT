//! Spec 107 T052: `aiAssisted` goes wherever the content goes, and nowhere
//! else.

use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::queries::lore::LoreQuery;
use crate::mcp::provenance::{AssistantWrite, Kind, record_assistant_write, record_human_edit};
use crate::test_support::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_app_state, try_test_connection,
};

fn schema() -> Schema<LoreQuery, EmptyMutation, EmptySubscription> {
    Schema::build(LoreQuery::default(), EmptyMutation, EmptySubscription)
        .data(test_app_state())
        .data(crate::mcp::ai_tag::loader(test_app_state()))
        .finish()
}

fn person(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::new_v4(),
        expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "user".to_owned(),
        disabled: false,
    }
}

const LIST: &str = "query($w: UUID!) { worldLoreEntries(worldId: $w) { id aiAssisted { client lastClient assistedFor { id } editedBy { id } } } }";

async fn list(world: Uuid, as_user: Uuid) -> async_graphql::Response {
    schema()
        .execute(
            Request::new(LIST)
                .variables(async_graphql::Variables::from_json(json!({ "w": world })))
                .data(person(as_user)),
        )
        .await
}

fn tag_of(response: &async_graphql::Response, entry: Uuid) -> Value {
    let data = response.data.clone().into_json().unwrap();
    data["worldLoreEntries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == json!(entry))
        .map(|e| e["aiAssisted"].clone())
        .expect("the entry is listed")
}

#[tokio::test]
async fn whoever_may_read_the_lore_reads_its_tag_and_nobody_else_does() {
    let mut conn = try_test_connection().expect("the test database");
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let stranger = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    insert_test_world_member(&mut conn, world, player, "Player");
    let tagged = insert_test_lore_entry(&mut conn, world, gm);
    let plain = insert_test_lore_entry(&mut conn, world, gm);
    record_assistant_write(
        &mut conn,
        &AssistantWrite {
            kind: Kind::LoreEntry,
            content_id: tagged,
            world_id: Some(world),
            connection_id: None,
            user_id: gm,
            client_name: "Claude",
            tool: "createLoreEntry",
            bytes: 10,
            since: Utc::now().naive_utc(),
        },
    )
    .unwrap();
    record_human_edit(&mut conn, Kind::LoreEntry, tagged, player).unwrap();

    let as_gm = list(world, gm).await;
    assert!(as_gm.errors.is_empty(), "{:?}", as_gm.errors);
    assert_eq!(
        tag_of(&as_gm, tagged),
        json!({
            "client": "Claude",
            "lastClient": null,
            "assistedFor": { "id": gm },
            "editedBy": [{ "id": player }],
        })
    );
    assert_eq!(tag_of(&as_gm, plain), Value::Null);

    let as_player = list(world, player).await;
    assert!(as_player.errors.is_empty(), "{:?}", as_player.errors);
    assert_eq!(tag_of(&as_player, tagged)["client"], json!("Claude"));
    assert_eq!(tag_of(&as_player, plain), Value::Null);

    let as_stranger = list(world, stranger).await;
    let data = as_stranger.data.clone().into_json().unwrap_or(Value::Null);
    let leaked = data["worldLoreEntries"]
        .as_array()
        .is_some_and(|entries| entries.iter().any(|e| e["id"] == json!(tagged)));
    assert!(!leaked, "a stranger read the entry and its tag");
}
