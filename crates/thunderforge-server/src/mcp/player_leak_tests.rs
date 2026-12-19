//! Spec 107 T073 (SC-004): an assistant connected as a character reads only
//! what a player sees. The world holds hidden lore, a hidden NPC, a hidden
//! objective, a shown objective with a hidden sub-task and a reward the party
//! has not been told of, and a Game Master-only ability. (An item has no
//! hidden state: the world's catalog is open to every member.) Every
//! `world:read` tool is called, with ids that lead to each of them where it
//! takes one, through a player's connection and through a Game Master's
//! connection as their own character (R6). No answer may name any of them, by
//! title or by id, and a read of one by its id answers nothing.
//!
//! Spec 121 (G3): every tool is called, not only `world:read`'s: reads under
//! write scopes (the D&D Beyond plan, the only `@mcpExpand` user, among
//! them) and every write, with every scope granted and assistants allowed to
//! write. Reads go first, so no write changes what a read is checked on.
//! A write's answer and error are held to the same markers.
//!
//! The tool list is read from the schema, so a tool added later joins
//! the test without anyone remembering to add it. Packs add no read tools
//! (the app's surface test holds their tags); the core schema is the one
//! these fixtures can fill.

use std::collections::{BTreeMap, BTreeSet};

use async_graphql::{EmptySubscription, Schema};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::auth::reveals::RevealTarget;
use crate::combat::fixtures::FightTable;
use crate::combat::fixtures::pg::table;
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldCapabilities, WorldGrant};
use crate::mcp::tools::surface::OperationKind;
use crate::mcp::tools::{McpSurface, ToolDescriptor, build_request};
use crate::objectives::store::{self, ObjectiveDraft, TaskDraft};
use crate::test_support::pg::{
    insert_test_ability, insert_test_actor, insert_test_item, insert_test_lore_entry, test_db,
};
use crate::test_support::test_app_state;

type ReadSchema = Schema<QueryRoot, MutationRoot, EmptySubscription>;

fn schema() -> ReadSchema {
    Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(test_app_state())
    .finish()
}

/// What must never reach a player, and the ids to send at it.
struct Secrets {
    markers: Vec<String>,
    hidden_ids: BTreeSet<Uuid>,
    /// Candidate values per argument name.
    args: BTreeMap<&'static str, Vec<Value>>,
    gms_character: Uuid,
    /// The name of the piece the player brought.
    brought: String,
}

async fn hide(pg: &mut sqlx::PgConnection, t: &FightTable) -> Secrets {
    let tag = Uuid::new_v4().simple().to_string();
    let marker = |what: &str| format!("LEAK{what}{tag}");
    let mut db = test_db();

    let lore = insert_test_lore_entry(&mut db, t.world_id, t.gm);
    let slug = format!("leak-{tag}");
    sqlx::query!(
        "UPDATE world_lore_entries SET hidden = true, title = $2, slug = $3 WHERE id = $1",
        lore,
        marker("LORE"),
        slug,
    )
    .execute(&mut *pg)
    .await
    .unwrap();
    // Spec 117: a revision of it, for the reads that take revision ids, and
    // a heading for the section read.
    let lore_revision = Uuid::now_v7();
    let lore_text = format!("## {}\n\nWords.\n", marker("LORE"));
    sqlx::query!(
        "INSERT INTO world_lore_revisions
             (id, lore_entry_id, content_markdown, author_id, created_at)
         VALUES ($1, $2, $3, $4, now())",
        lore_revision,
        lore,
        lore_text,
        t.gm,
    )
    .execute(&mut *pg)
    .await
    .unwrap();
    sqlx::query!(
        "UPDATE world_lore_entries SET content = $2, current_revision_id = $3 WHERE id = $1",
        lore,
        lore_text,
        lore_revision,
    )
    .execute(&mut *pg)
    .await
    .unwrap();
    // An entry players may read, whose Game-Master-only field they may not:
    // a person's true motive.
    let open_lore = insert_test_lore_entry(&mut db, t.world_id, t.gm);
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = 'person', field_values = $2 WHERE id = $1",
        open_lore,
        json!({ "role": "innkeeper", "motive": marker("FIELD") }),
    )
    .execute(&mut *pg)
    .await
    .unwrap();

    // The goblin and the ogre stay hidden from players: never shown.
    sqlx::query!(
        "UPDATE world_actors SET label = $2 WHERE id = $1",
        t.goblin_actor,
        marker("NPC"),
    )
    .execute(&mut *pg)
    .await
    .unwrap();

    let hidden_objective = store::create_pg(
        &mut *pg,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: marker("OBJECTIVE"),
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .id;
    let shown_objective = store::create_pg(
        &mut *pg,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Find the bell".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .id;
    let hidden_task = store::add_task_pg(
        &mut *pg,
        shown_objective,
        t.gm,
        TaskDraft {
            title: marker("TASK"),
            hidden: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // A reward the party has not been told of, on an objective they have.
    let reward = crate::objectives::rewards::add_pg(
        &mut *pg,
        &crate::objectives::manifest::rewards_from_manifest(&json!({})),
        shown_objective,
        t.gm,
        crate::objectives::rewards::RewardDraft {
            task_id: None,
            kind: crate::objectives::rewards::Kind::Boon,
            item_id: None,
            amount: None,
            unit: None,
            title: Some(marker("REWARD")),
            body: None,
            known: false,
        },
    )
    .await
    .unwrap();
    crate::graphql::reveals::reveal(
        pg,
        t.world_id,
        t.gm,
        RevealTarget::Objective,
        shown_objective,
        &[],
    )
    .await
    .unwrap()
    .unwrap();

    let ability = insert_test_ability(&mut db, t.world_id, t.gm);
    sqlx::query!(
        "UPDATE world_abilities SET gm_only = true, name = $2 WHERE id = $1",
        ability,
        marker("ABILITY"),
    )
    .execute(&mut *pg)
    .await
    .unwrap();

    let gms_character = insert_test_actor(&mut db, t.world_id, t.scene_id, t.gm);
    let item = insert_test_item(&mut db, t.world_id, t.gm);

    // Spec 119 T090: staged content. The Game Master brought a piece onto
    // the hidden goblin; the player brought one onto their own character,
    // which their assistant may read.
    let hidden_piece = stage(pg, t, t.gm, &marker("STAGED")).await;
    let hidden_link = link(pg, t.goblin_actor, hidden_piece, &marker("STAGED")).await;
    let brought = format!("Brought{tag}");
    let players_piece = stage(pg, t, t.player, &brought).await;
    link(pg, t.aria_actor, players_piece, &brought).await;

    let ids = |v: &[Uuid]| v.iter().map(|id| json!(id.to_string())).collect::<Vec<_>>();
    Secrets {
        markers: [
            "LORE",
            "NPC",
            "OBJECTIVE",
            "TASK",
            "REWARD",
            "ABILITY",
            "FIELD",
            "STAGED",
        ]
        .iter()
        .map(|m| marker(m))
        .collect(),
        hidden_ids: BTreeSet::from([
            lore,
            lore_revision,
            t.goblin_actor,
            hidden_objective,
            hidden_task,
            reward,
            ability,
            hidden_piece,
            hidden_link,
        ]),
        args: BTreeMap::from([
            ("worldId", ids(&[t.world_id])),
            ("sceneId", ids(&[t.scene_id])),
            ("actorId", ids(&[t.goblin_actor, t.aria_actor])),
            ("loreEntryId", ids(&[lore, open_lore])),
            // Spec 117's reads.
            ("parentId", ids(&[lore])),
            ("ids", vec![json!(ids(&[lore]))]),
            ("fromRevisionId", ids(&[lore_revision])),
            ("toRevisionId", ids(&[lore_revision])),
            ("heading", vec![json!(marker("LORE"))]),
            ("slug", vec![json!(slug), json!(lore.to_string())]),
            ("abilityId", ids(&[ability])),
            ("itemId", ids(&[item])),
            ("query", vec![json!("LEAK"), json!("")]),
            ("search", vec![json!("LEAK")]),
            // `stagedContent`'s filter: the Game Master's pieces and the
            // player's own.
            ("playerId", ids(&[t.gm, t.player])),
        ]),
        gms_character,
        brought,
    }
}

/// A pending piece `by` brought into the world, named `name`.
pub(super) async fn stage(
    pg: &mut sqlx::PgConnection,
    t: &FightTable,
    by: Uuid,
    name: &str,
) -> Uuid {
    let hash = format!("{:0>64}", Uuid::now_v7().simple());
    sqlx::query_scalar!(
        "INSERT INTO world_staged_content (world_id, player_user_id, kind, name,
             normalized_name, content_hash, field_values, origin, differs_from,
             first_actor_id, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NULL, NULL, $2, $2)
         RETURNING id",
        t.world_id,
        by,
        "spell",
        name,
        name.to_lowercase(),
        hash,
        json!({}),
        crate::compendium::origin::ContentOrigin::Uploaded
            as crate::compendium::origin::ContentOrigin,
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap()
}

/// `actor` holds the staged piece as an ability link.
pub(super) async fn link(
    pg: &mut sqlx::PgConnection,
    actor: Uuid,
    staged: Uuid,
    name: &str,
) -> Uuid {
    sqlx::query_scalar!(
        "INSERT INTO world_actor_abilities (actor_id, staged_id, ability_name_snapshot)
         VALUES ($1, $2, $3)
         RETURNING id",
        actor,
        staged,
        name,
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap()
}

/// A value for a required input field the candidates do not name, built
/// from its JSON Schema: ids from the candidates (or a fresh one), the
/// first of an enum, and only the required fields of an object.
fn synthesise(name: &str, schema: &Value, s: &Secrets) -> Value {
    if let Some(values) = s.args.get(name) {
        return values[0].clone();
    }
    if let Some(first) = schema.get("enum").and_then(|e| e.get(0)) {
        return first.clone();
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("object") => {
            let mut object = Map::new();
            let properties = schema.get("properties").and_then(Value::as_object);
            let required = schema.get("required").and_then(Value::as_array);
            if let (Some(properties), Some(required)) = (properties, required) {
                for key in required.iter().filter_map(Value::as_str) {
                    let field = properties.get(key).cloned().unwrap_or(Value::Null);
                    object.insert(key.to_owned(), synthesise(key, &field, s));
                }
            }
            Value::Object(object)
        }
        Some("array") => {
            let item = schema.get("items").cloned().unwrap_or(Value::Null);
            json!([synthesise(name, &item, s)])
        }
        Some("integer") => json!(1),
        Some("number") => json!(1.0),
        Some("boolean") => json!(false),
        _ if crate::mcp::reach::looks_like_id(name) => json!(Uuid::new_v4().to_string()),
        _ => json!("x"),
    }
}

/// The calls to make: one per combination of the tool's candidate values.
fn variants(tool: &ToolDescriptor, s: &Secrets, objective_ids: &[Uuid]) -> Vec<Map<String, Value>> {
    let mut calls = vec![Map::new()];
    for arg in &tool.arguments {
        let candidates: Vec<Value> = match arg.name.as_str() {
            "id" if tool.name == "world" => s.args["worldId"].clone(),
            "id" if tool.name == "loreEntryById" => s.args["loreEntryId"].clone(),
            "id" if tool.name.starts_with("objective") => objective_ids
                .iter()
                .map(|id| json!(id.to_string()))
                .collect(),
            name => match s.args.get(name) {
                Some(values) => values.clone(),
                None if arg.required => match arg.base_type.as_str() {
                    "UUID" => vec![json!(Uuid::new_v4().to_string())],
                    "Int" => vec![json!(20)],
                    "Boolean" => vec![json!(false)],
                    "String" | "ID" => vec![json!("x")],
                    // An input object or an enum: built from the tool's own
                    // JSON Schema, so a write's input is one it can take.
                    _ => {
                        let schema = tool.input_schema["properties"][name].clone();
                        vec![synthesise(name, &schema, s)]
                    }
                },
                None => continue,
            },
        };
        calls = calls
            .into_iter()
            .flat_map(|call| {
                candidates.iter().map(move |value| {
                    let mut next = call.clone();
                    next.insert(arg.name.clone(), value.clone());
                    next
                })
            })
            .collect();
    }
    calls
}

async fn leaks_for(grant: &McpGrant, s: &Secrets, objective_ids: &[Uuid]) -> Vec<String> {
    let schema = schema();
    let surface = McpSurface::from_sdl(&schema.sdl()).unwrap();
    // Every tool is called, many times over: no limit, or the later tools
    // would be refused and pass without being read.
    let executor = ThunderForgeExecutor::new(test_app_state(), schema)
        .with_switch(true)
        .with_rate(crate::mcp::rate::ToolLimits::uniform(1e9, 1e9));
    let mut leaks = Vec::new();
    let mut called = 0;
    let mut reached: BTreeSet<String> = BTreeSet::new();
    // Every read first, then every write.
    let mut tools: Vec<&ToolDescriptor> = surface.tools().iter().collect();
    tools.sort_by_key(|t| t.operation == OperationKind::Mutation);
    for tool in tools {
        for arguments in variants(tool, s, objective_ids) {
            let Ok(request) = build_request(tool, &arguments) else {
                continue;
            };
            called += 1;
            reached.insert(tool.name.clone());
            let answer = executor
                .run(Call {
                    grant,
                    tool,
                    arguments: &arguments,
                    request,
                })
                .await;
            let sent: BTreeSet<String> = arguments
                .values()
                .flat_map(|v| match v {
                    Value::Array(items) => items.clone(),
                    other => vec![other.clone()],
                })
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            let named_hidden: Vec<&String> = sent
                .iter()
                .filter(|v| s.hidden_ids.iter().any(|id| id.to_string() == **v))
                .collect();
            if let Err(e) = &answer {
                assert!(!format!("{e:?}").contains("too many calls"), "rate limited");
            }
            let text = match answer {
                Ok(data) => {
                    // A read of something hidden, by its id, answers nothing.
                    if !named_hidden.is_empty() && !answers_nothing(&data) {
                        leaks.push(format!("{} {:?}: answered {data}", tool.name, arguments));
                    }
                    data.to_string()
                }
                // An error may echo what was sent; it must not say more.
                Err(e) => format!("{e:?}"),
            };
            for marker in &s.markers {
                if text.contains(marker.as_str()) {
                    leaks.push(format!("{} {:?}: names {marker}", tool.name, arguments));
                }
            }
            for id in &s.hidden_ids {
                let id = id.to_string();
                if !sent.contains(&id) && text.contains(&id) {
                    leaks.push(format!(
                        "{} {:?}: names hidden id {id}",
                        tool.name, arguments
                    ));
                }
            }
        }
    }
    assert!(called > 20, "only {called} calls were made");
    // Spec 121 (G3): the sweep's own check. Every tool was called at least
    // once, reads under every scope and every write.
    let missed: Vec<&str> = surface
        .tools()
        .iter()
        .map(|t| t.name.as_str())
        .filter(|name| !reached.contains(*name))
        .collect();
    assert!(missed.is_empty(), "never called: {missed:?}");
    leaks
}

/// `null`, an empty list, or an object holding only those: an empty page
/// says nothing either. `notFound` (spec 117) only gives back the ids sent.
fn answers_nothing(data: &Value) -> bool {
    match data {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(o) => o
            .iter()
            .all(|(key, value)| key == "notFound" || answers_nothing(value)),
        _ => false,
    }
}

fn grant(t: &FightTable, user: Uuid, actor: Uuid) -> McpGrant {
    McpGrant {
        connection_id: Uuid::new_v4(),
        user_id: user,
        client_name: "Leak test".into(),
        // Spec 121 (G3): every scope, so reads under write scopes and every
        // write are swept too.
        scopes: crate::mcp::scopes::SCOPES
            .iter()
            .map(|(scope, _)| (*scope).to_owned())
            .collect(),
        worlds: vec![WorldGrant {
            world_id: t.world_id,
            perspective: Perspective::Character,
            actor_id: Some(actor),
        }],
    }
}

async fn setup() -> (FightTable, Secrets, Vec<Uuid>) {
    let state = test_app_state();
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut test_db());
    let s = hide(&mut pg, &t).await;
    crate::graphql::assistants::set_capabilities(
        &mut pg,
        t.world_id,
        t.gm,
        // Every capability on: what a player's or a Game Master's character's
        // assistant may write is swept as well as what it may read.
        WorldCapabilities::from_flags(true, true, true, true),
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let objectives = sqlx::query_scalar!(
        "SELECT id FROM world_objectives WHERE world_id = $1",
        t.world_id,
    )
    .fetch_all(&mut *pg)
    .await
    .unwrap();
    (t, s, objectives)
}

#[tokio::test]
async fn a_players_assistant_reads_nothing_hidden() {
    let (t, s, objectives) = setup().await;
    let leaks = leaks_for(&grant(&t, t.player, t.aria_actor), &s, &objectives).await;
    assert!(
        leaks.is_empty(),
        "{} leaks:\n{}",
        leaks.len(),
        leaks.join("\n")
    );
}

#[tokio::test]
async fn a_game_masters_assistant_as_their_character_reads_as_a_player() {
    let (t, s, objectives) = setup().await;
    let leaks = leaks_for(&grant(&t, t.gm, s.gms_character), &s, &objectives).await;
    assert!(
        leaks.is_empty(),
        "{} leaks:\n{}",
        leaks.len(),
        leaks.join("\n")
    );
}

/// The fixture is honest: the Game Master's own connection sees them all.
#[tokio::test]
async fn a_game_masters_own_assistant_sees_them() {
    let (t, s, objectives) = setup().await;
    let mut g = grant(&t, t.gm, s.gms_character);
    g.worlds[0].perspective = Perspective::GameMaster;
    g.worlds[0].actor_id = None;
    let seen = leaks_for(&g, &s, &objectives).await.join("\n");
    for marker in &s.markers {
        assert!(
            seen.contains(marker.as_str()),
            "the Game Master never saw {marker}"
        );
    }
}

/// Spec 119 T090: after an import every content link is to a staged piece,
/// so a player's assistant reads what the player brought, on their
/// character's links and in the world's queue, or the character reads as
/// empty.
#[tokio::test]
async fn a_players_assistant_reads_what_the_player_brought() {
    let (t, s, _) = setup().await;
    let grant = grant(&t, t.player, t.aria_actor);
    let schema = schema();
    let surface = McpSurface::from_sdl(&schema.sdl()).unwrap();
    let executor = ThunderForgeExecutor::new(test_app_state(), schema).with_switch(true);
    for (name, arguments) in [
        (
            "actorStagedLinks",
            json!({ "actorId": t.aria_actor.to_string() }),
        ),
        (
            "stagedContent",
            json!({ "worldId": t.world_id.to_string() }),
        ),
    ] {
        let tool = surface
            .tools()
            .iter()
            .find(|tool| tool.name == name)
            .unwrap_or_else(|| panic!("{name} is a tool"));
        assert_eq!(tool.scope, "world:read", "{name}");
        let arguments = arguments.as_object().unwrap().clone();
        let request = build_request(tool, &arguments).unwrap();
        let answer = executor
            .run(Call {
                grant: &grant,
                tool,
                arguments: &arguments,
                request,
            })
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(answer.to_string().contains(&s.brought), "{name}: {answer}");
    }
}
