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
//! The tool list is read from the schema, so a read tool added later joins
//! the test without anyone remembering to add it. Packs add no read tools
//! (the app's surface test holds their tags); the core schema is the one
//! these fixtures can fill.

use std::collections::{BTreeMap, BTreeSet};

use async_graphql::{EmptySubscription, Schema};
use diesel::prelude::*;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::auth::reveals::RevealTarget;
use crate::combat::fixtures::{FightTable, table};
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldCapabilities, WorldGrant};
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
}

/// `conn` is a Diesel connection for area D's objective and reward stores,
/// which have no sqlx twins on this branch yet (TODO(109): area D); `pg`
/// does the rest.
async fn hide(conn: &mut PgConnection, pg: &mut sqlx::PgConnection, t: &FightTable) -> Secrets {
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

    // The goblin and the ogre stay hidden from players: never shown.
    sqlx::query!(
        "UPDATE world_actors SET label = $2 WHERE id = $1",
        t.goblin_actor,
        marker("NPC"),
    )
    .execute(&mut *pg)
    .await
    .unwrap();

    // TODO(109): area D: `store::create`, `store::add_task` and
    // `rewards::add` move to their sqlx twins when area D lands.

    let hidden_objective = store::create(
        conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: marker("OBJECTIVE"),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    let shown_objective = store::create(
        conn,
        t.world_id,
        t.gm,
        ObjectiveDraft {
            title: "Find the bell".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    let hidden_task = store::add_task(
        conn,
        shown_objective,
        t.gm,
        TaskDraft {
            title: marker("TASK"),
            hidden: true,
            ..Default::default()
        },
    )
    .unwrap();
    // A reward the party has not been told of, on an objective they have.
    let reward = crate::objectives::rewards::add(
        conn,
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

    let ids = |v: &[Uuid]| v.iter().map(|id| json!(id.to_string())).collect::<Vec<_>>();
    Secrets {
        markers: ["LORE", "NPC", "OBJECTIVE", "TASK", "REWARD", "ABILITY"]
            .iter()
            .map(|m| marker(m))
            .collect(),
        hidden_ids: BTreeSet::from([
            lore,
            t.goblin_actor,
            hidden_objective,
            hidden_task,
            reward,
            ability,
        ]),
        args: BTreeMap::from([
            ("worldId", ids(&[t.world_id])),
            ("sceneId", ids(&[t.scene_id])),
            ("actorId", ids(&[t.goblin_actor, t.aria_actor])),
            ("loreEntryId", ids(&[lore])),
            ("slug", vec![json!(slug), json!(lore.to_string())]),
            ("abilityId", ids(&[ability])),
            ("itemId", ids(&[item])),
            ("query", vec![json!("LEAK"), json!("")]),
            ("search", vec![json!("LEAK")]),
        ]),
        gms_character,
    }
}

/// The calls to make: one per combination of the tool's candidate values.
fn variants(tool: &ToolDescriptor, s: &Secrets, objective_ids: &[Uuid]) -> Vec<Map<String, Value>> {
    let mut calls = vec![Map::new()];
    for arg in &tool.arguments {
        let candidates: Vec<Value> = match arg.name.as_str() {
            "id" if tool.name == "world" => s.args["worldId"].clone(),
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
                    _ => vec![json!("x")],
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
        .with_rate(crate::mcp::rate::RateLimiter::new(1e9, 1e9));
    let mut leaks = Vec::new();
    let mut called = 0;
    for tool in surface.tools().iter().filter(|t| t.scope == "world:read") {
        for arguments in variants(tool, s, objective_ids) {
            let Ok(request) = build_request(tool, &arguments) else {
                continue;
            };
            called += 1;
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
    leaks
}

/// `null`, or an object whose only field is `null`.
fn answers_nothing(data: &Value) -> bool {
    match data {
        Value::Null => true,
        Value::Object(o) => o.values().all(Value::is_null),
        _ => false,
    }
}

fn grant(t: &FightTable, user: Uuid, actor: Uuid) -> McpGrant {
    McpGrant {
        connection_id: Uuid::new_v4(),
        user_id: user,
        client_name: "Leak test".into(),
        scopes: BTreeSet::from(["world:read".to_owned()]),
        worlds: vec![WorldGrant {
            world_id: t.world_id,
            perspective: Perspective::Character,
            actor_id: Some(actor),
        }],
    }
}

async fn setup() -> (FightTable, Secrets, Vec<Uuid>) {
    let state = test_app_state();
    // TODO(109): area D: the fight table and the objective stores are on
    // Diesel until area D's twins land.
    let mut conn = crate::test_support::try_test_connection().expect("the test database");
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut conn);
    let s = hide(&mut conn, &mut pg, &t).await;
    crate::graphql::assistants::set_capabilities(
        &mut pg,
        t.world_id,
        t.gm,
        WorldCapabilities::from_flags(true, false, true, false),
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
