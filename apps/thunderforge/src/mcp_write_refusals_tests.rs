//! Spec 107 T046: an assistant's write is refused as a person's would be,
//! in the app's own words, and a refused write leaves no trace: no tag, no
//! write counted, no event.
//!
//! Against the merged schema, because both refusals come from the real
//! resolvers and the guards around them, not from the executor.

use async_graphql::{Request, Schema, Variables};
use chrono::Utc;
use diesel::prelude::*;
use serde_json::{Map, Value, json};
use thunderforge_server::auth_middleware::AuthenticatedUser;
use thunderforge_server::graphql::SubscriptionRoot;
use thunderforge_server::mcp::executor::{Call, ThunderForgeExecutor};
use thunderforge_server::mcp::grant::{McpGrant, Perspective, WorldGrant};
use thunderforge_server::mcp::scopes::SCOPES;
use thunderforge_server::mcp::tools::server::ToolError;
use thunderforge_server::mcp::tools::{McpSurface, build_request};
use thunderforge_server::play_pause::{TriggerDetail, pause_world};
use thunderforge_server::schema::{
    content_ai_provenance, content_ai_writes, world_events, world_lore_entries,
};
use thunderforge_server::test_support::{
    insert_test_actor, insert_test_lore_entry, insert_test_scene, insert_test_user,
    insert_test_world, insert_test_world_member, test_app_state, try_test_connection,
};
use uuid::Uuid;

use crate::schema_roots::{AppMutationRoot, AppQueryRoot, AppSchema};

fn merged_schema() -> AppSchema {
    Schema::build(
        AppQueryRoot::default(),
        AppMutationRoot::default(),
        SubscriptionRoot,
    )
    .data(test_app_state())
    .finish()
}

fn grant(user: Uuid, world: Uuid, perspective: Perspective, actor: Option<Uuid>) -> McpGrant {
    McpGrant {
        connection_id: Uuid::new_v4(),
        user_id: user,
        client_name: "Refusals test".into(),
        scopes: SCOPES.iter().map(|(s, _)| (*s).to_owned()).collect(),
        worlds: vec![WorldGrant {
            world_id: world,
            perspective,
            actor_id: actor,
        }],
    }
}

async fn call(grant: &McpGrant, tool: &str, args: Value) -> Result<Value, ToolError> {
    let schema = merged_schema();
    let surface = McpSurface::from_sdl(&schema.sdl()).expect("the tools");
    let tool = surface.tool(tool).expect("the tool").clone();
    let args: Map<String, Value> = args.as_object().cloned().unwrap();
    let request = build_request(&tool, &args).expect("a request");
    ThunderForgeExecutor::new(test_app_state(), schema)
        .with_switch(true)
        .run(Call {
            grant,
            tool: &tool,
            arguments: &args,
            request,
        })
        .await
}

/// What the same mutation answers the same person through the app.
async fn as_person(user: Uuid, query: &str, variables: Value) -> Vec<String> {
    let response = merged_schema()
        .execute(
            Request::new(query)
                .variables(Variables::from_json(variables))
                .data(AuthenticatedUser {
                    user_id: user,
                    session_id: Uuid::new_v4(),
                    expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
                    is_admin: false,
                    role: "user".to_owned(),
                    disabled: false,
                }),
        )
        .await;
    response.errors.into_iter().map(|e| e.message).collect()
}

fn traces(conn: &mut PgConnection, world: Uuid) -> (i64, i64, i64) {
    let tags = content_ai_provenance::table
        .filter(content_ai_provenance::world_id.eq(world))
        .count()
        .get_result(conn)
        .unwrap();
    let writes = content_ai_writes::table
        .filter(content_ai_writes::world_id.eq(world))
        .count()
        .get_result(conn)
        .unwrap();
    let events = world_events::table
        .filter(world_events::world_id.eq(world))
        .filter(world_events::event_code.eq(45))
        .count()
        .get_result(conn)
        .unwrap();
    (tags, writes, events)
}

#[tokio::test]
async fn a_paused_world_refuses_an_assistants_write_with_its_reason_and_records_nothing() {
    let mut conn = try_test_connection().expect("the test database");
    let gm = insert_test_user(&mut conn);
    let operator = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    pause_world(
        &mut conn,
        operator,
        world,
        "Abuse at this table.",
        TriggerDetail::operator(),
    )
    .expect("paused");

    let result = call(
        &grant(gm, world, Perspective::GameMaster, None),
        "createLoreEntry",
        json!({ "input": { "worldId": world, "title": "While paused" } }),
    )
    .await;
    let refusal = match result {
        Err(e) => e.to_string(),
        Ok(v) => panic!("a paused world took the write: {v}"),
    };
    let app = as_person(
        gm,
        "mutation($i: CreateLoreEntryInput!) { createLoreEntry(input: $i) { id } }",
        json!({ "i": { "worldId": world, "title": "While paused" } }),
    )
    .await;
    assert!(!app.is_empty(), "the app took the write too");
    assert!(
        app.iter().any(|m| refusal.contains(m.as_str())),
        "the assistant read {refusal:?}, a person reads {app:?}"
    );
    assert_eq!(traces(&mut conn, world), (0, 0, 0));
}

#[tokio::test]
async fn a_players_assistant_is_refused_a_hidden_draft_as_the_player_is() {
    let mut conn = try_test_connection().expect("the test database");
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    insert_test_world_member(&mut conn, world, player, "Player");
    let scene = insert_test_scene(&mut conn, world, gm);
    let character = insert_test_actor(&mut conn, world, scene, player);
    let draft = insert_test_lore_entry(&mut conn, world, gm);
    diesel::update(world_lore_entries::table.find(draft))
        .set(world_lore_entries::hidden.eq(true))
        .execute(&mut conn)
        .unwrap();

    let args = json!({ "input": { "loreEntryId": draft, "title": "Rewritten" } });
    let player_grant = grant(player, world, Perspective::Character, Some(character));

    // Off by default: the world's Game Master has not let players' assistants
    // in, and the call stops before any resolver.
    match call(&player_grant, "updateLoreEntry", args.clone()).await {
        Err(ToolError::Refused(why)) => assert_eq!(
            why,
            "refused: this world's Game Master has not allowed assistants like this one here"
        ),
        other => panic!("players' assistants are off, yet: {other:?}"),
    }

    // Let in, and allowed to write: the draft is still the Game Master's,
    // and the lore resolver says so in the words it says it to the player.
    diesel::sql_query(
        "INSERT INTO world_assistant_capabilities \
         (world_id, players_connect, players_write, game_masters_connect, gm_character_write, updated_by) \
         VALUES ($1, true, true, true, false, $2)",
    )
    .bind::<diesel::sql_types::Uuid, _>(world)
    .bind::<diesel::sql_types::Uuid, _>(gm)
    .execute(&mut conn)
    .unwrap();
    let refusal = match call(&player_grant, "updateLoreEntry", args).await {
        Err(ToolError::GraphQl(messages)) => messages.join("; "),
        other => panic!("a player's assistant was not refused by the app: {other:?}"),
    };
    let app = as_person(
        player,
        "mutation($i: UpdateLoreEntryInput!) { updateLoreEntry(input: $i) { id } }",
        json!({ "i": { "loreEntryId": draft, "title": "Rewritten" } }),
    )
    .await;
    assert!(!app.is_empty(), "the app let the player rewrite the draft");
    assert_eq!(
        refusal,
        app.join("; "),
        "the assistant and the player read different words"
    );
    let title: String = world_lore_entries::table
        .find(draft)
        .select(world_lore_entries::title)
        .first(&mut conn)
        .unwrap();
    assert_ne!(title, "Rewritten");
    assert_eq!(traces(&mut conn, world), (0, 0, 0));
}
