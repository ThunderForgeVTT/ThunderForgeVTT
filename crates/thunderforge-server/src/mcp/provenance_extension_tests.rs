//! Spec 107 T045: a person's own edit joins the tag; nothing else does.

use async_graphql::{EmptySubscription, Request, Schema, Variables};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use super::HumanEdits;
use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::LoreMutation;
use crate::graphql::queries::lore::LoreQuery;
use crate::mcp::grant::McpCall;
use crate::mcp::provenance::{AssistantWrite, Kind, load, record_assistant_write_pg};
use crate::test_support::pg::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

type TestSchema = Schema<LoreQuery, LoreMutation, EmptySubscription>;

fn schema() -> TestSchema {
    Schema::build(LoreQuery, LoreMutation, EmptySubscription)
        .data(test_app_state())
        .extension(HumanEdits)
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

const RENAME: &str =
    "mutation($input: UpdateLoreEntryInput!) { updateLoreEntry(input: $input) { title } }";

fn rename(entry: Uuid, title: &str) -> Variables {
    Variables::from_json(json!({ "input": { "loreEntryId": entry, "title": title } }))
}

struct World {
    gm: Uuid,
    world: Uuid,
}

fn world() -> World {
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    World { gm, world }
}

async fn assisted(w: &World) -> Uuid {
    let entry = insert_test_lore_entry(&mut test_db(), w.world, w.gm);
    let mut conn = crate::db::acquire(&test_app_state().pg).await.unwrap();
    record_assistant_write_pg(
        &mut conn,
        &AssistantWrite {
            kind: Kind::LoreEntry,
            content_id: entry,
            world_id: Some(w.world),
            connection_id: None,
            user_id: w.gm,
            client_name: "Claude",
            tool: "createLoreEntry",
            bytes: 10,
            since: Utc::now().naive_utc(),
        },
    )
    .await
    .unwrap();
    entry
}

async fn editors(entry: Uuid) -> Option<Vec<Option<Uuid>>> {
    let mut conn = crate::db::acquire(&test_app_state().pg).await.unwrap();
    load(&mut conn, Kind::LoreEntry, &[entry])
        .await
        .unwrap()
        .remove(&entry)
        .map(|row| row.edited_by)
}

#[tokio::test]
async fn a_persons_edit_to_assisted_lore_records_them() {
    let w = world();
    let entry = assisted(&w).await;
    let response = schema()
        .execute(
            Request::new(RENAME)
                .variables(rename(entry, "Renamed"))
                .data(person(w.gm)),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(editors(entry).await, Some(vec![Some(w.gm)]));
}

#[tokio::test]
async fn an_edit_to_unassisted_lore_records_nothing() {
    let w = world();
    let entry = insert_test_lore_entry(&mut test_db(), w.world, w.gm);
    let response = schema()
        .execute(
            Request::new(RENAME)
                .variables(rename(entry, "Renamed"))
                .data(person(w.gm)),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(editors(entry).await, None);
}

#[tokio::test]
async fn an_assistants_own_call_is_not_a_human_edit() {
    let w = world();
    let entry = assisted(&w).await;
    let response = schema()
        .execute(
            Request::new(RENAME)
                .variables(rename(entry, "Renamed"))
                .data(person(w.gm))
                .data(McpCall {
                    connection_id: Uuid::new_v4(),
                    user_id: w.gm,
                    client_name: "Claude".into(),
                    tool: "updateLoreEntry".into(),
                    writes: true,
                }),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(editors(entry).await, Some(vec![]));
}

#[tokio::test]
async fn a_failed_edit_records_nothing() {
    let w = world();
    let entry = assisted(&w).await;
    let stranger = insert_test_user(&mut test_db());
    let response = schema()
        .execute(
            Request::new(RENAME)
                .variables(rename(entry, "Renamed"))
                .data(person(stranger)),
        )
        .await;
    assert!(!response.errors.is_empty(), "a stranger may not rename it");
    assert_eq!(editors(entry).await, Some(vec![]));
}
