//! Spec 107 T021: no read tool reaches a world outside the grant.
//!
//! The person runs two worlds and granted one. Every tool tagged
//! `world:read` in the merged schema, packs included, is called with ids
//! from the other world, and every call must be refused before it runs.
//! The list is read from the schema, so a tool added later joins the test
//! without anyone remembering to add it.

use std::collections::{BTreeMap, BTreeSet};

use async_graphql::Schema;
use serde_json::{Map, Value, json};
use thunderforge_server::graphql::SubscriptionRoot;
use thunderforge_server::mcp::executor::{Call, ThunderForgeExecutor};
use thunderforge_server::mcp::grant::{McpGrant, Perspective, WorldGrant};
use thunderforge_server::mcp::reach::{IdKind, kind_of};
use thunderforge_server::mcp::tools::server::ToolError;
use thunderforge_server::mcp::tools::{McpSurface, ToolDescriptor, build_request};
use thunderforge_server::test_support::{
    insert_test_ability, insert_test_actor, insert_test_item, insert_test_lore_entry,
    insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    test_app_state, try_test_connection,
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

/// An id of each kind, all in the world the grant leaves out.
fn ungranted_ids(
    conn: &mut diesel::PgConnection,
    user: Uuid,
    world: Uuid,
) -> BTreeMap<IdKind, Uuid> {
    let scene = insert_test_scene(conn, world, user);
    BTreeMap::from([
        (IdKind::World, world),
        (IdKind::Scene, scene),
        (IdKind::Actor, insert_test_actor(conn, world, scene, user)),
        (IdKind::LoreEntry, insert_test_lore_entry(conn, world, user)),
        (IdKind::Item, insert_test_item(conn, world, user)),
        (IdKind::Ability, insert_test_ability(conn, world, user)),
        // No fixture makes one; an id leading nowhere is refused the same way.
        (IdKind::Objective, Uuid::new_v4()),
        (IdKind::Task, Uuid::new_v4()),
    ])
}

/// The arguments a tool needs, its ids from `ids`. `None` when the tool
/// reaches no world at all (an account's own compendium).
fn arguments(tool: &ToolDescriptor, ids: &BTreeMap<IdKind, Uuid>) -> Option<Map<String, Value>> {
    let bare = thunderforge_server::mcp::reach::BARE_ID
        .iter()
        .find(|(name, _)| *name == tool.name)
        .map(|(_, kind)| *kind);
    let mut args = Map::new();
    let mut reaches_a_world = false;
    for arg in &tool.arguments {
        let kind = if arg.name == "id" {
            bare
        } else {
            kind_of(&arg.name)
        };
        match kind {
            Some(IdKind::AccountScoped) => {
                args.insert(arg.name.clone(), json!(Uuid::new_v4().to_string()));
            }
            Some(kind) => {
                reaches_a_world = true;
                let id = ids[&kind].to_string();
                let value = if arg.graphql_type.starts_with('[') {
                    json!([id])
                } else {
                    json!(id)
                };
                args.insert(arg.name.clone(), value);
            }
            None if arg.required => {
                let value = match arg.base_type.as_str() {
                    "Int" => json!(1),
                    "Float" => json!(1.0),
                    "Boolean" => json!(false),
                    _ => json!("x"),
                };
                args.insert(arg.name.clone(), value);
            }
            None => {}
        }
    }
    reaches_a_world.then_some(args)
}

#[tokio::test]
async fn no_read_tool_reaches_a_world_outside_the_grant() {
    let mut conn = try_test_connection().expect("the test database");
    let user = insert_test_user(&mut conn);
    let granted = insert_test_world(&mut conn, user);
    insert_test_world_member(&mut conn, granted, user, "Owner");
    let other = insert_test_world(&mut conn, user);
    insert_test_world_member(&mut conn, other, user, "Owner");
    let ids = ungranted_ids(&mut conn, user, other);

    let grant = McpGrant {
        // Never written: the audit row fails its foreign key and is skipped
        // with a warning, which is all this test needs of it.
        connection_id: Uuid::new_v4(),
        user_id: user,
        client_name: "Honesty test".into(),
        scopes: BTreeSet::from(["world:read".to_owned()]),
        worlds: vec![WorldGrant {
            world_id: granted,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
    };

    let schema = merged_schema();
    let surface = McpSurface::from_sdl(&schema.sdl()).expect("the tools");
    let executor = ThunderForgeExecutor::new(test_app_state(), schema).with_switch(true);

    let mut checked = Vec::new();
    let mut leaked = Vec::new();
    for tool in surface.tools().iter().filter(|t| t.scope == "world:read") {
        let Some(args) = arguments(tool, &ids) else {
            continue;
        };
        let request = build_request(tool, &args).expect("a request");
        let result = executor
            .run(Call {
                grant: &grant,
                tool,
                arguments: &args,
                request,
            })
            .await;
        match result {
            Err(ToolError::Refused(_)) => checked.push(tool.name.clone()),
            other => leaked.push(format!("{}: {other:?}", tool.name)),
        }
    }
    assert!(leaked.is_empty(), "reached past the grant: {leaked:#?}");
    assert!(
        checked.len() >= 20,
        "too few tools were checked to mean anything: {checked:?}"
    );
}
