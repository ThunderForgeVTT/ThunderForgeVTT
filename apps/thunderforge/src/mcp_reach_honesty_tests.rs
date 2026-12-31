//! Spec 107 T021: no tool, read or write, reaches a world outside the grant.
//!
//! The person runs two worlds and granted one, with every scope. Every tool
//! in the merged schema, packs included, is called with ids from the other
//! world (inside input objects too), and every call must be refused before
//! it runs: a write that got through would have changed the other world.
//! The list is read from the schema, so a tool added later joins the test
//! without anyone remembering to add it.

use std::collections::BTreeMap;

use async_graphql::Schema;
use async_graphql::parser::types::TypeKind;
use serde_json::{Map, Value, json};
use thunderforge_server::graphql::SubscriptionRoot;
use thunderforge_server::mcp::executor::{Call, ThunderForgeExecutor};
use thunderforge_server::mcp::grant::{McpGrant, Perspective, WorldGrant};
use thunderforge_server::mcp::reach::{BARE_ID, IdKind, kind_of, tool_kind_of};
use thunderforge_server::mcp::scopes::SCOPES;
use thunderforge_server::mcp::tools::server::ToolError;
use thunderforge_server::mcp::tools::surface::SchemaIndex;
use thunderforge_server::mcp::tools::{McpSurface, ToolDescriptor, build_request};
use thunderforge_server::test_support::pg::{
    TestDb, insert_test_ability, insert_test_actor, insert_test_item, insert_test_lore_entry,
    insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use thunderforge_server::test_support::test_app_state;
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

/// A pending piece `user` brought into `world` (spec 048).
fn staged_piece(conn: &mut TestDb, world: Uuid, user: Uuid) -> Uuid {
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "INSERT INTO world_staged_content (world_id, player_user_id, kind, name,
                     normalized_name, content_hash, field_values, origin, created_by, updated_by)
                 VALUES ($1, $2, 'spell', 'Honesty', 'honesty', $3, '{}', 'Uploaded', $2, $2)
                 RETURNING id",
                world,
                user,
                format!("{:0>64}", Uuid::now_v7().simple()),
            )
            .fetch_one(c)
            .await
            .expect("a staged piece")
        })
    })
}

/// A share of `user`'s generator with `world`, and a request through it
/// awaiting `user`'s decision (spec 125): (share, request). The same rows
/// as reach's own tests.
fn share_and_request(conn: &mut TestDb, world: Uuid, user: Uuid) -> (Uuid, Uuid) {
    conn.run(move |c| {
        Box::pin(async move {
            let share = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO connection_shares
           (id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, targets,
            created_by, updated_by)
         VALUES ($1, 'local_ai', $2, $3, $4, 'A', 'waits_for_approval', 'own_characters', $4, $4)",
                share,
                Uuid::now_v7(),
                world,
                user,
            )
            .execute(&mut *c)
            .await
            .expect("a share");
            let request = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO shared_requests
           (id, share_id, world_id, asker_id, asker_name, kind, subject_id, approval,
            created_by, updated_by)
         VALUES ($1, $2, $3, $4, 'B', 'local_ai', $5, 'awaiting', $4, $4)",
                request,
                share,
                world,
                user,
                Uuid::now_v7(),
            )
            .execute(&mut *c)
            .await
            .expect("a request");
            (share, request)
        })
    })
}

/// An id of each kind, all in the world the grant leaves out.
fn ungranted_ids(conn: &mut TestDb, user: Uuid, world: Uuid) -> BTreeMap<IdKind, Uuid> {
    let scene = insert_test_scene(conn, world, user);
    let actor = insert_test_actor(conn, world, scene, user);
    let (share, request) = share_and_request(conn, world, user);
    BTreeMap::from([
        (IdKind::World, world),
        (IdKind::Scene, scene),
        (IdKind::Actor, actor),
        // Spec 121: kinds added since this map was written (specs 112, 113,
        // 118) had no entry, so the test panicked before checking anything. A
        // picture's target is the other world's actor.
        (IdKind::ImageTarget, actor),
        (IdKind::LoreEntry, insert_test_lore_entry(conn, world, user)),
        (IdKind::Item, insert_test_item(conn, world, user)),
        (IdKind::Ability, insert_test_ability(conn, world, user)),
        // No fixture makes one; an id leading nowhere is refused the same way.
        (IdKind::Objective, Uuid::new_v4()),
        (IdKind::Task, Uuid::new_v4()),
        (IdKind::LoreRevision, Uuid::new_v4()),
        (IdKind::LoreImage, Uuid::new_v4()),
        (IdKind::SceneImage, Uuid::new_v4()),
        (IdKind::LoreKind, Uuid::new_v4()),
        (IdKind::SessionRecap, Uuid::new_v4()),
        (IdKind::LoreAlias, Uuid::new_v4()),
        (IdKind::ItemEffect, Uuid::new_v4()),
        (IdKind::AbilityEffect, Uuid::new_v4()),
        (IdKind::PlannedReward, Uuid::new_v4()),
        (IdKind::InventoryEntry, Uuid::new_v4()),
        (IdKind::ActorAbility, Uuid::new_v4()),
        (IdKind::LoreRelationship, Uuid::new_v4()),
        (IdKind::LoreRelationshipType, Uuid::new_v4()),
        (IdKind::ImageJob, Uuid::new_v4()),
        (IdKind::DndBeyondJob, Uuid::new_v4()),
        // Spec 124 US5: a picture to report; one leading nowhere is refused
        // the same way.
        (IdKind::GeneratedPicture, Uuid::new_v4()),
        // Spec 121 US7: the adopt tools' staged piece, a real one.
        (IdKind::StagedContent, staged_piece(conn, world, user)),
        // `rollBackActor`'s import. Making a real one takes a sheet read;
        // an id leading nowhere is refused the same way, and its `actorId`
        // is the other world's actor.
        (IdKind::ActorImport, Uuid::new_v4()),
        // Spec 129: a picture reference and a place's view; one
        // leading nowhere is refused the same way.
        (IdKind::PictureReference, Uuid::new_v4()),
        (IdKind::PlaceView, Uuid::new_v4()),
        // Spec 125: a real share with the other world, and a real request
        // through it awaiting the person's own decision, so it is theirs
        // and only the grant stands in the way.
        (IdKind::ConnectionShare, share),
        (IdKind::SharedRequest, request),
    ])
}

/// A value for an argument or input field of type `base`,
/// ids from `ids`, and whether it reaches a world. Input objects are filled
/// field by field: reach reads ids wherever they sit, before the schema
/// validates anything, so only the ids have to be right.
fn fill(
    index: &SchemaIndex,
    base: &str,
    list: bool,
    kind: Option<IdKind>,
    ids: &BTreeMap<IdKind, Uuid>,
) -> (Value, bool) {
    let wrap = |v: Value| if list { json!([v]) } else { v };
    match kind {
        // Spec 125's own connection is account-scoped too: reach skips it
        // and the resolver checks it is the caller's.
        Some(IdKind::AccountScoped | IdKind::OwnConnection) => {
            return (wrap(json!(Uuid::new_v4().to_string())), false);
        }
        Some(kind) => return (wrap(json!(ids[&kind].to_string())), true),
        None => {}
    }
    if let Some(def) = index.get(base)
        && let TypeKind::InputObject(input) = &def.kind
    {
        let mut object = Map::new();
        let mut reaches = false;
        for field in &input.fields {
            let field = &field.node;
            let ty = field.ty.node.to_string();
            let field_base = ty
                .trim_matches(|c| c == '[' || c == ']' || c == '!')
                .to_owned();
            let field_kind = kind_of(field.name.node.as_str());
            let nested = index
                .get(&field_base)
                .is_some_and(|d| matches!(d.kind, TypeKind::InputObject(_)));
            // Keep the ids reach maps, nested inputs, and required scalars;
            // an id reach does not map (an edit-conflict check) is left out.
            let keep = match field_kind {
                Some(_) => true,
                None if field_base == "UUID" => false,
                None => nested || ty.ends_with('!'),
            };
            if !keep {
                continue;
            }
            let (value, r) = fill(index, &field_base, ty.starts_with('['), field_kind, ids);
            reaches |= r;
            object.insert(field.name.node.to_string(), value);
        }
        return (wrap(Value::Object(object)), reaches);
    }
    let scalar = match base {
        "Int" => json!(1),
        "Float" => json!(1.0),
        "Boolean" => json!(false),
        "JSON" => json!({}),
        _ => json!("x"),
    };
    (wrap(scalar), false)
}

/// The arguments a tool needs, its ids from `ids`. `None` when the tool
/// reaches no world at all (an account's own compendium or shelf).
fn arguments(
    index: &SchemaIndex,
    tool: &ToolDescriptor,
    ids: &BTreeMap<IdKind, Uuid>,
) -> Option<Map<String, Value>> {
    let bare = BARE_ID
        .iter()
        .find(|(name, _)| *name == tool.name)
        .map(|(_, kind)| *kind);
    let mut args = Map::new();
    let mut reaches_a_world = false;
    for arg in &tool.arguments {
        let kind = if arg.name == "id" {
            bare
        } else {
            tool_kind_of(&tool.name, &arg.name)
        };
        let is_input = index
            .get(&arg.base_type)
            .is_some_and(|d| matches!(d.kind, TypeKind::InputObject(_)));
        if kind.is_none() && !arg.required && !is_input {
            continue;
        }
        let list = arg.graphql_type.starts_with('[');
        let (value, reaches) = fill(index, &arg.base_type, list, kind, ids);
        reaches_a_world |= reaches;
        args.insert(arg.name.clone(), value);
    }
    reaches_a_world.then_some(args)
}

#[tokio::test]
async fn no_tool_reaches_a_world_outside_the_grant() {
    let mut conn = test_db();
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
        // Every scope: the grant's worlds are the only limit under test.
        scopes: SCOPES.iter().map(|(s, _)| (*s).to_owned()).collect(),
        worlds: vec![WorldGrant {
            world_id: granted,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
    };

    let schema = merged_schema();
    let sdl = schema.sdl();
    let index = SchemaIndex::parse(&sdl).expect("the schema parses");
    let surface = McpSurface::from_sdl(&sdl).expect("the tools");
    let executor = ThunderForgeExecutor::new(test_app_state(), schema).with_switch(true);

    let mut checked = Vec::new();
    let mut leaked = Vec::new();
    for tool in surface.tools() {
        let Some(args) = arguments(&index, tool, &ids) else {
            continue;
        };
        let request = build_request(tool, &args).expect("a request");
        // A connection per call: one would hit the rate limit after twenty,
        // and a refusal for that reason proves nothing about reach.
        let grant = McpGrant {
            connection_id: Uuid::new_v4(),
            ..grant.clone()
        };
        let result = executor
            .run(Call {
                grant: &grant,
                tool,
                arguments: &args,
                request,
            })
            .await;
        match result {
            // Only reach's refusal counts: anything else stopping the call
            // would hide a leak.
            Err(ToolError::Refused(why))
                if why.ends_with("is not one of this connection's worlds") =>
            {
                checked.push(tool.name.clone());
            }
            other => leaked.push(format!("{}: {other:?}", tool.name)),
        }
    }
    assert!(leaked.is_empty(), "reached past the grant: {leaked:#?}");
    assert!(
        checked.len() >= 40 && checked.iter().any(|t| t == "createLoreEntry"),
        "too few tools were checked to mean anything: {checked:?}"
    );
}
