//! Spec 108 (FR-028, T004): a secret block's words reach no reader who may
//! not see it, through any lore surface, and reach the Game Master
//! through every one.

use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
use chrono::Utc;
use diesel::prelude::*;
use serde_json::json;
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::queries::lore::LoreQuery;
use crate::schema::{world_lore_entries, world_lore_revisions};
use crate::test_support::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_app_state, try_test_connection,
};

const SECRET_WORD: &str = "Quillfeather";
const OPEN_WORD: &str = "Cauldronsign";

fn schema() -> Schema<LoreQuery, EmptyMutation, EmptySubscription> {
    Schema::build(LoreQuery, EmptyMutation, EmptySubscription)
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

const EVERY_SURFACE: &str = r#"
query($w: UUID!, $e: String!, $id: UUID!, $q: String!) {
  worldLoreEntries(worldId: $w) { id content renderedHtml }
  loreEntry(worldId: $w, slug: $e) { content renderedHtml }
  loreEntryRevisions(loreEntryId: $id) { contentMarkdown renderedHtml }
  searchLore(worldId: $w, query: $q) { entry { id content } excerpt }
}"#;

async fn read_all(world: Uuid, entry: Uuid, as_user: Uuid, query: &str) -> String {
    let response = schema()
        .execute(
            Request::new(EVERY_SURFACE)
                .variables(async_graphql::Variables::from_json(json!({
                    "w": world, "e": entry.to_string(), "id": entry, "q": query
                })))
                .data(person(as_user)),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap().to_string()
}

#[tokio::test]
async fn a_secret_reaches_the_game_master_everywhere_and_a_player_nowhere() {
    let mut conn = try_test_connection().expect("the test database");
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    insert_test_world_member(&mut conn, world, player, "Player");
    let entry = insert_test_lore_entry(&mut conn, world, gm);
    let content = format!(
        "# The Cauldron\n\nThe {OPEN_WORD} hangs crooked.\n\n:::secret ab12cd\nThe familiar is called {SECRET_WORD}.\n:::\n\n:::notice\nCredit stopped.\n:::\n"
    );
    let revision = Uuid::now_v7();
    diesel::insert_into(world_lore_revisions::table)
        .values((
            world_lore_revisions::id.eq(revision),
            world_lore_revisions::lore_entry_id.eq(entry),
            world_lore_revisions::content_markdown.eq(&content),
            world_lore_revisions::author_id.eq(gm),
            world_lore_revisions::created_at.eq(Utc::now().naive_utc()),
        ))
        .execute(&mut conn)
        .expect("revision");
    diesel::update(world_lore_entries::table.find(entry))
        .set((
            world_lore_entries::content.eq(&content),
            world_lore_entries::current_revision_id.eq(revision),
        ))
        .execute(&mut conn)
        .expect("content");

    let seen_by_player = read_all(world, entry, player, OPEN_WORD).await;
    assert!(seen_by_player.contains(OPEN_WORD), "{seen_by_player}");
    assert!(!seen_by_player.contains(SECRET_WORD), "{seen_by_player}");
    assert!(!seen_by_player.contains("ab12cd"), "{seen_by_player}");
    assert!(!seen_by_player.contains("lore-secret"), "{seen_by_player}");
    assert!(
        seen_by_player.contains("lore-doc-notice"),
        "{seen_by_player}"
    );

    // Searching for the secret's own word finds nothing for the player.
    let searched = read_all(world, entry, player, SECRET_WORD).await;
    assert!(searched.contains("\"searchLore\":[]"), "{searched}");

    let seen_by_gm = read_all(world, entry, gm, SECRET_WORD).await;
    assert!(seen_by_gm.contains(SECRET_WORD), "{seen_by_gm}");
    assert!(seen_by_gm.contains("lore-secret"), "{seen_by_gm}");
    assert!(!seen_by_gm.contains("\"searchLore\":[]"), "{seen_by_gm}");
}
