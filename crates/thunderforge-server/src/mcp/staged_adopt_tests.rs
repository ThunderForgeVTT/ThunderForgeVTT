//! Spec 121 US7: the Game Master's own assistant adopts staged content, as
//! the Game Master asks (ADR-051: it assists, it never decides alone).
//!
//! - Adopting one piece, then all of one player's, makes world content the
//!   characters now hold.
//! - Only the world's Game Master's own connection may: a player's
//!   assistant, a Game Master's character connection, a connection without
//!   `items:write` and a Game Master of another world are refused.
//! - Adopt-all takes what that player had pending when it ran, nothing else
//!   (spec 048 FR-033a).
//! - The call is audited, and what it made is marked AI-assisted.

use std::collections::BTreeSet;

use async_graphql::{EmptySubscription, Schema};
use serde_json::{Value, json};
use uuid::Uuid;

use super::player_leak_tests::{link, stage};
use crate::combat::fixtures::FightTable;
use crate::combat::fixtures::pg::table;
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldCapabilities, WorldGrant};
use crate::mcp::scopes::SCOPES;
use crate::mcp::tools::{McpSurface, build_request};
use crate::test_support::pg::{insert_test_world, insert_test_world_member, test_db};
use crate::test_support::test_app_state;

type CoreSchema = Schema<QueryRoot, MutationRoot, EmptySubscription>;

const REFUSED: &str =
    "refused: only the world's Game Master's own assistant may adopt staged content";

struct Harness {
    surface: McpSurface,
    executor: ThunderForgeExecutor<CoreSchema>,
}

impl Harness {
    fn new() -> Self {
        let schema = Schema::build(
            QueryRoot::default(),
            MutationRoot::default(),
            EmptySubscription,
        )
        .data(test_app_state())
        .finish();
        let surface = McpSurface::from_sdl(&schema.sdl()).expect("the tools");
        let executor = ThunderForgeExecutor::new(test_app_state(), schema)
            .with_switch(true)
            .with_rate(crate::mcp::rate::ToolLimits::uniform(1e9, 1e9));
        Self { surface, executor }
    }

    async fn call(&self, grant: &McpGrant, tool: &str, arguments: Value) -> Result<Value, String> {
        let tool = self
            .surface
            .tool(tool)
            .unwrap_or_else(|| panic!("{tool} is a tool"));
        let Value::Object(arguments) = arguments else {
            panic!("arguments are an object")
        };
        let request = build_request(tool, &arguments).map_err(|e| e.to_string())?;
        self.executor
            .run(Call {
                grant,
                tool,
                arguments: &arguments,
                request,
            })
            .await
            .map_err(|e| e.to_string())
    }
}

fn scopes(without: Option<&str>) -> BTreeSet<String> {
    SCOPES
        .iter()
        .map(|(s, _)| *s)
        .filter(|s| Some(*s) != without)
        .map(str::to_owned)
        .collect()
}

/// An assistant connection of `user` that exists, so its calls and writes
/// can be recorded against it.
pub(crate) async fn connection(pg: &mut sqlx::PgConnection, user: Uuid) -> Uuid {
    let client = sqlx::query_scalar!(
        "INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
         VALUES ($1, 'Adopt test', $2, 'dynamic')
         RETURNING id",
        format!("test-{}", Uuid::new_v4()),
        &["http://localhost/cb".to_owned()][..],
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap();
    sqlx::query_scalar!(
        "INSERT INTO assistant_connections
             (user_id, client_id, client_name, scopes, created_by, updated_by)
         VALUES ($1, $2, 'Adopt test', $3, $1, $1)
         RETURNING id",
        user,
        client,
        &scopes(None).into_iter().collect::<Vec<_>>()[..],
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap()
}

fn grant(
    connection_id: Uuid,
    user: Uuid,
    world: Uuid,
    perspective: Perspective,
    actor: Option<Uuid>,
    scopes: BTreeSet<String>,
) -> McpGrant {
    McpGrant {
        connection_id,
        user_id: user,
        client_name: "Adopt test".into(),
        scopes,
        worlds: vec![WorldGrant {
            world_id: world,
            perspective,
            actor_id: actor,
        }],
    }
}

/// The table, with every assistant capability on so only the adopt rule
/// itself can refuse.
async fn setup(pg: &mut sqlx::PgConnection) -> FightTable {
    let t = table(&mut test_db());
    crate::graphql::assistants::set_capabilities(
        pg,
        t.world_id,
        t.gm,
        WorldCapabilities::from_flags(true, true, true, true),
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    t
}

async fn state_of(pg: &mut sqlx::PgConnection, staged: Uuid) -> String {
    sqlx::query_scalar!(
        "SELECT state::text AS \"state!\" FROM world_staged_content WHERE id = $1",
        staged
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap()
}

async fn adopted_ability(pg: &mut sqlx::PgConnection, staged: Uuid) -> Option<Uuid> {
    sqlx::query_scalar!(
        "SELECT adopted_ability_id FROM world_staged_content WHERE id = $1",
        staged
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_game_masters_assistant_adopts_one_then_all_of_a_player() {
    let h = Harness::new();
    let state = test_app_state();
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let t = setup(&mut pg).await;
    let tag = Uuid::new_v4().simple().to_string();
    let one = stage(&mut pg, &t, t.player, &format!("One{tag}")).await;
    let one_link = link(&mut pg, t.aria_actor, one, &format!("One{tag}")).await;
    let two = stage(&mut pg, &t, t.player, &format!("Two{tag}")).await;
    let two_link = link(&mut pg, t.aria_actor, two, &format!("Two{tag}")).await;
    let three = stage(&mut pg, &t, t.player, &format!("Three{tag}")).await;
    let connection_id = connection(&mut pg, t.gm).await;
    let gm = grant(
        connection_id,
        t.gm,
        t.world_id,
        Perspective::GameMaster,
        None,
        scopes(None),
    );

    let answer = h
        .call(&gm, "adoptStagedContent", json!({ "id": one }))
        .await
        .expect("the Game Master's assistant adopts");
    assert!(answer.to_string().contains(&one.to_string()), "{answer}");
    assert_eq!(state_of(&mut pg, one).await, "adopted");
    assert_eq!(state_of(&mut pg, two).await, "pending");

    let answer = h
        .call(
            &gm,
            "adoptAllStagedContent",
            json!({ "worldId": t.world_id, "playerId": t.player }),
        )
        .await
        .expect("and all of one player's");
    for piece in [two, three] {
        assert!(answer.to_string().contains(&piece.to_string()), "{answer}");
        assert_eq!(state_of(&mut pg, piece).await, "adopted");
    }

    // World content now, held by the character.
    let mut made = Vec::new();
    for (piece, held) in [(one, one_link), (two, two_link)] {
        let ability = adopted_ability(&mut pg, piece).await.expect("an ability");
        let row = sqlx::query!(
            "SELECT ability_id, staged_id FROM world_actor_abilities WHERE id = $1",
            held
        )
        .fetch_one(&mut *pg)
        .await
        .unwrap();
        assert_eq!(row.ability_id, Some(ability));
        assert_eq!(row.staged_id, None);
        let world = sqlx::query_scalar!(
            "SELECT world_id FROM world_abilities WHERE id = $1",
            ability
        )
        .fetch_one(&mut *pg)
        .await
        .unwrap();
        assert_eq!(world, t.world_id);
        made.push(ability);
    }
    made.push(adopted_ability(&mut pg, three).await.expect("an ability"));

    // Audited, and what was made marked AI-assisted for this connection.
    let calls: Vec<(String, String)> = sqlx::query!(
        "SELECT tool, outcome FROM assistant_calls WHERE connection_id = $1 ORDER BY id",
        connection_id
    )
    .fetch_all(&mut *pg)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.tool, r.outcome))
    .collect();
    assert_eq!(
        calls,
        vec![
            ("adoptStagedContent".to_owned(), "ok".to_owned()),
            ("adoptAllStagedContent".to_owned(), "ok".to_owned()),
        ]
    );
    for ability in made {
        let marked = sqlx::query!(
            "SELECT w.tool, w.connection_id, p.client_name
               FROM content_ai_writes w
               JOIN content_ai_provenance p ON p.kind = w.kind AND p.content_id = w.content_id
              WHERE w.kind = 'ability' AND w.content_id = $1",
            ability
        )
        .fetch_all(&mut *pg)
        .await
        .unwrap();
        assert_eq!(marked.len(), 1, "{ability} marked once");
        assert_eq!(marked[0].connection_id, Some(connection_id));
        assert_eq!(marked[0].client_name, "Adopt test");
        assert!(marked[0].tool.starts_with("adopt"), "{}", marked[0].tool);
    }
}

#[tokio::test]
async fn adopt_all_takes_only_what_that_player_had_pending() {
    let h = Harness::new();
    let state = test_app_state();
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let t = setup(&mut pg).await;
    let tag = Uuid::new_v4().simple().to_string();
    let pending = stage(&mut pg, &t, t.player, &format!("Pending{tag}")).await;
    let declined = stage(&mut pg, &t, t.player, &format!("Declined{tag}")).await;
    sqlx::query!(
        "UPDATE world_staged_content SET state = 'declined' WHERE id = $1",
        declined
    )
    .execute(&mut *pg)
    .await
    .unwrap();
    let someone_elses = stage(&mut pg, &t, t.stranger, &format!("Else{tag}")).await;
    let gm = grant(
        Uuid::new_v4(),
        t.gm,
        t.world_id,
        Perspective::GameMaster,
        None,
        scopes(None),
    );

    let answer = h
        .call(
            &gm,
            "adoptAllStagedContent",
            json!({ "worldId": t.world_id, "playerId": t.player }),
        )
        .await
        .expect("adopted");
    let later = stage(&mut pg, &t, t.player, &format!("Later{tag}")).await;

    let said = answer.to_string();
    assert!(said.contains(&pending.to_string()), "{said}");
    for left in [declined, someone_elses] {
        assert!(!said.contains(&left.to_string()), "{said}");
    }
    assert_eq!(state_of(&mut pg, pending).await, "adopted");
    assert_eq!(state_of(&mut pg, declined).await, "declined");
    assert_eq!(state_of(&mut pg, someone_elses).await, "pending");
    assert_eq!(state_of(&mut pg, later).await, "pending");
}

#[tokio::test]
async fn only_the_worlds_game_masters_own_assistant_may_adopt() {
    let h = Harness::new();
    let state = test_app_state();
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let t = setup(&mut pg).await;
    let tag = Uuid::new_v4().simple().to_string();
    let piece = stage(&mut pg, &t, t.player, &format!("Piece{tag}")).await;
    // Another world the same Game Master runs.
    let mut db = test_db();
    let elsewhere = insert_test_world(&mut db, t.gm);
    insert_test_world_member(&mut db, elsewhere, t.gm, "Owner");
    // A Trusted Player may adopt in the app (spec 048), so only the rule
    // itself can refuse their assistant.
    sqlx::query!(
        "UPDATE world_members SET role = 'TrustedPlayer' WHERE world_id = $1 AND user_id = $2",
        t.world_id,
        t.stranger,
    )
    .execute(&mut *pg)
    .await
    .unwrap();

    let cases = [
        (
            "a player's assistant",
            grant(
                Uuid::new_v4(),
                t.player,
                t.world_id,
                Perspective::Character,
                Some(t.aria_actor),
                scopes(None),
            ),
            Some(REFUSED),
        ),
        (
            "a Trusted Player's assistant",
            grant(
                Uuid::new_v4(),
                t.stranger,
                t.world_id,
                Perspective::Character,
                Some(t.ogre_actor),
                scopes(None),
            ),
            Some(REFUSED),
        ),
        (
            "a Game Master's assistant as their character",
            grant(
                Uuid::new_v4(),
                t.gm,
                t.world_id,
                Perspective::Character,
                Some(t.goblin_actor),
                scopes(None),
            ),
            None,
        ),
        (
            "a Game Master's assistant without items:write",
            grant(
                Uuid::new_v4(),
                t.gm,
                t.world_id,
                Perspective::GameMaster,
                None,
                scopes(Some("items:write")),
            ),
            None,
        ),
        (
            "a Game Master's assistant of another world",
            grant(
                Uuid::new_v4(),
                t.gm,
                elsewhere,
                Perspective::GameMaster,
                None,
                scopes(None),
            ),
            None,
        ),
    ];
    for (who, grant, words) in &cases {
        for (tool, args) in [
            ("adoptStagedContent", json!({ "id": piece })),
            (
                "adoptAllStagedContent",
                json!({ "worldId": t.world_id, "playerId": t.player }),
            ),
        ] {
            let answer = h.call(grant, tool, args).await;
            let Err(said) = answer else {
                panic!("{who}: {tool} ran: {answer:?}")
            };
            assert!(said.starts_with("refused"), "{who}: {tool}: {said}");
            if let Some(words) = words {
                assert_eq!(&said, words, "{who}: {tool}");
            }
        }
        assert_eq!(state_of(&mut pg, piece).await, "pending", "{who}");
    }

    // The world's "Game Masters connecting" switch, off: even the Game
    // Master's own assistant is refused.
    crate::graphql::assistants::set_capabilities(
        &mut pg,
        t.world_id,
        t.gm,
        WorldCapabilities::from_flags(true, true, false, true),
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let own = grant(
        Uuid::new_v4(),
        t.gm,
        t.world_id,
        Perspective::GameMaster,
        None,
        scopes(None),
    );
    let said = h
        .call(&own, "adoptStagedContent", json!({ "id": piece }))
        .await
        .expect_err("switched off");
    assert!(said.starts_with("refused"), "{said}");
    assert_eq!(state_of(&mut pg, piece).await, "pending");
}

/// The rule itself, without a database: a world reached as Game Master,
/// granted as Game Master, and nothing else.
#[test]
fn game_master_only_is_the_game_masters_connection_alone() {
    use crate::mcp::reach::{GAME_MASTER_ONLY, Reached, Refused, game_master_only};
    let world = Uuid::new_v4();
    let reached = |runs_world| Reached {
        world_id: world,
        sent: world.to_string(),
        capabilities: WorldCapabilities::from_flags(true, true, true, true),
        runs_world,
    };
    let as_gm = grant(
        Uuid::nil(),
        Uuid::nil(),
        world,
        Perspective::GameMaster,
        None,
        scopes(None),
    );
    let as_character = grant(
        Uuid::nil(),
        Uuid::nil(),
        world,
        Perspective::Character,
        Some(Uuid::nil()),
        scopes(None),
    );
    for tool in GAME_MASTER_ONLY {
        assert_eq!(game_master_only(&as_gm, tool, &[reached(true)]), Ok(()));
        for (grant, reached) in [
            (&as_gm, vec![]),
            (&as_gm, vec![reached(false)]),
            (&as_character, vec![reached(true)]),
            (&as_character, vec![reached(false)]),
        ] {
            assert!(
                matches!(
                    game_master_only(grant, tool, &reached),
                    Err(Refused::GameMasterOnly { .. })
                ),
                "{tool}"
            );
        }
    }
    // Any other tool is not this rule's.
    assert_eq!(
        game_master_only(&as_character, "stagedContent", &[]),
        Ok(())
    );
}
