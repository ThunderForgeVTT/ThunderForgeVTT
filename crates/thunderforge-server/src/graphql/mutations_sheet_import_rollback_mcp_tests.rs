//! Spec 121 (follow-up to US7): the Game Master's own assistant rolls a
//! character back to before an import, as the Game Master asks, so a bad
//! import can be undone and done again without the app.
//!
//! - The world's Game Master's own connection rolls back: the sheet's fields
//!   and links return to the snapshot, the table's play stays (FR-044a), and
//!   `actorImports` lists the rollback. The call is audited and the actor
//!   marked AI-assisted.
//! - A player's assistant, a Trusted Player's, and a Game Master's character
//!   connection are refused by `GAME_MASTER_ONLY`, and change nothing.
//! - An import of another world, or of another actor, is refused: reach
//!   refuses a world outside the grant, and the resolver refuses an import
//!   that is not the named actor's, even in a world the Game Master runs.

use std::collections::BTreeSet;

use async_graphql::{EmptySubscription, Schema};

use super::*;
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldCapabilities, WorldGrant};
use crate::mcp::scopes::SCOPES;
use crate::mcp::staged_adopt_tests::connection;
use crate::mcp::tools::{McpSurface, build_request};

type CoreSchema = Schema<QueryRoot, MutationRoot, EmptySubscription>;

const REFUSED: &str =
    "refused: only the world's Game Master's own assistant may roll a character back";

struct Harness {
    surface: McpSurface,
    executor: ThunderForgeExecutor<CoreSchema>,
}

impl Harness {
    fn new() -> Self {
        // The resolver reads the play-state targets from the system packs
        // under the state's directories; the tests' default base directory
        // has none, so point it at the repository's own.
        let mut state = test_app_state();
        state.directories.systems_dir = systems_dir();
        let schema = Schema::build(
            QueryRoot::default(),
            MutationRoot::default(),
            EmptySubscription,
        )
        .data(state.clone())
        .finish();
        let surface = McpSurface::from_sdl(&schema.sdl()).expect("the tools");
        let executor = ThunderForgeExecutor::new(state, schema)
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

fn every_scope() -> BTreeSet<String> {
    SCOPES.iter().map(|(s, _)| (*s).to_owned()).collect()
}

/// A connection of `user` to `worlds`, each seen from `perspective`.
fn grant(
    connection_id: Uuid,
    user: Uuid,
    worlds: &[Uuid],
    perspective: Perspective,
    actor: Option<Uuid>,
) -> McpGrant {
    McpGrant {
        connection_id,
        user_id: user,
        client_name: "Rollback test".into(),
        scopes: every_scope(),
        worlds: worlds
            .iter()
            .map(|world| WorldGrant {
                world_id: *world,
                perspective,
                actor_id: actor,
            })
            .collect(),
    }
}

impl Table {
    /// Every assistant capability on, so only the rules under test refuse.
    async fn assistants_welcome(&self) {
        let mut pg = crate::db::acquire(&self.state.pg).await.unwrap();
        crate::graphql::assistants::set_capabilities(
            &mut pg,
            self.world,
            self.gm,
            WorldCapabilities::from_flags(true, true, true, true),
            chrono::Utc::now(),
        )
        .await
        .unwrap();
    }

    fn imports(&self) -> i64 {
        self.counts().0
    }
}

#[tokio::test]
async fn the_game_masters_assistant_rolls_a_character_back_and_play_stays() {
    let h = Harness::new();
    let t = table();
    t.assistants_welcome().await;
    let player = t.claimant().await;
    t.bring(player, FIGHTER_WIZARD, &[]).await;
    let links_at_five = t.ability_links();
    let max_hp_at_five = t.resource("max_hp");
    let label_at_five = t.label_and_origin().0;
    let bad = t.bring(player, LEVEL_SIX, &[]).await;
    assert_ne!(t.ability_links(), links_at_five, "level six links more");
    t.play();

    let mut pg = crate::db::acquire(&t.state.pg).await.unwrap();
    let connection_id = connection(&mut pg, t.gm).await;
    let gm = grant(
        connection_id,
        t.gm,
        &[t.world],
        Perspective::GameMaster,
        None,
    );
    let answer = h
        .call(
            &gm,
            "rollBackActor",
            json!({ "actorId": t.actor, "toImportId": bad.id }),
        )
        .await
        .expect("the Game Master's assistant rolls back");
    let record = &answer["rollBackActor"];
    assert_eq!(record["kind"], json!("rollback"), "{answer}");
    assert_eq!(record["restoredFrom"], json!(bad.id), "{answer}");

    // The sheet is level five's again; the table's play is kept.
    assert_eq!(t.ability_links(), links_at_five);
    assert_eq!(t.resource("max_hp"), max_hp_at_five);
    assert_eq!(t.label_and_origin().0, label_at_five);
    assert_eq!(t.resource("current_hp"), json!(7));
    assert_eq!(t.resource("death_save_failures"), json!(1));
    assert_eq!(t.resource("spell_slots_used"), json!({ "level_1": 2 }));
    assert_eq!(t.rolled_back_events().len(), 1);

    // The assistant sees it in the actor's history.
    let history = h
        .call(&gm, "actorImports", json!({ "actorId": t.actor }))
        .await
        .expect("the history");
    let kinds: Vec<&Value> = history["actorImports"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|r| &r["kind"])
        .collect();
    assert_eq!(kinds[0], &json!("rollback"), "{history}");

    // Audited, and the actor marked AI-assisted for this connection.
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
    assert_eq!(calls[0], ("rollBackActor".to_owned(), "ok".to_owned()));
    let marked = sqlx::query_scalar!(
        "SELECT tool FROM content_ai_writes
          WHERE kind = 'actor' AND content_id = $1 AND connection_id = $2",
        t.actor,
        connection_id
    )
    .fetch_all(&mut *pg)
    .await
    .unwrap();
    assert_eq!(marked, vec!["rollBackActor".to_owned()]);
}

#[tokio::test]
async fn only_the_worlds_game_masters_own_assistant_may_roll_back() {
    let h = Harness::new();
    let t = table();
    t.assistants_welcome().await;
    let player = t.claimant().await;
    let first = t.bring(player, FIGHTER_WIZARD, &[]).await;
    // A Trusted Player who may edit the character in the app.
    let trusted = t.member("TrustedPlayer");
    t.grant(trusted, "Editor");
    let links = t.ability_links();

    let cases = [
        (
            "a player's assistant",
            grant(
                Uuid::new_v4(),
                player,
                &[t.world],
                Perspective::Character,
                Some(t.actor),
            ),
        ),
        (
            "a Trusted Player's assistant",
            grant(
                Uuid::new_v4(),
                trusted,
                &[t.world],
                Perspective::Character,
                Some(t.actor),
            ),
        ),
        (
            // Bound to this very character, so only the Game-Master-only
            // rule itself can refuse it.
            "a Game Master's assistant as their character",
            grant(
                Uuid::new_v4(),
                t.gm,
                &[t.world],
                Perspective::Character,
                Some(t.actor),
            ),
        ),
    ];
    for (who, grant) in &cases {
        let said = h
            .call(
                grant,
                "rollBackActor",
                json!({ "actorId": t.actor, "toImportId": first.id }),
            )
            .await
            .expect_err(who);
        assert_eq!(said, REFUSED, "{who}");
    }
    assert_eq!(t.imports(), 1, "a refusal writes no record");
    assert_eq!(t.ability_links(), links, "a refusal changes nothing");
    assert!(t.rolled_back_events().is_empty());
}

#[tokio::test]
async fn an_import_of_another_world_or_actor_is_refused() {
    let h = Harness::new();
    let t = table();
    t.assistants_welcome().await;
    let player = t.claimant().await;
    let ours = t.bring(player, FIGHTER_WIZARD, &[]).await;

    // Another world, with an import of its own, that our Game Master also
    // runs.
    let other = table();
    other.assistants_welcome().await;
    let their_player = other.claimant().await;
    let theirs = other.bring(their_player, FIGHTER_WIZARD, &[]).await;
    insert_test_world_member(&mut test_db(), other.world, t.gm, "GM");

    // Another actor in our world.
    let scene = sqlx::query_scalar!("SELECT scene_id FROM world_actors WHERE id = $1", t.actor)
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
    let npc = insert_test_actor(&mut test_db(), t.world, scene, t.gm);

    let ours_only = grant(
        Uuid::new_v4(),
        t.gm,
        &[t.world],
        Perspective::GameMaster,
        None,
    );
    let both = grant(
        Uuid::new_v4(),
        t.gm,
        &[t.world, other.world],
        Perspective::GameMaster,
        None,
    );
    let cases = [
        // Reach: the import's world is not this connection's.
        ("another world's import", &ours_only, t.actor, theirs.id),
        // The resolver: both worlds are the Game Master's, but the import
        // is not this actor's.
        (
            "another world's import, both worlds granted",
            &both,
            t.actor,
            theirs.id,
        ),
        ("another actor's import", &ours_only, npc, ours.id),
    ];
    for (what, grant, actor, import) in cases {
        let said = h
            .call(
                grant,
                "rollBackActor",
                json!({ "actorId": actor, "toImportId": import }),
            )
            .await
            .expect_err(what);
        assert!(
            said.starts_with("refused") || said.contains("not this character's"),
            "{what}: {said}"
        );
    }
    assert_eq!(t.imports(), 1, "nothing rolled back here");
    assert_eq!(other.imports(), 1, "nothing rolled back there");
    assert!(t.rolled_back_events().is_empty());
    assert!(other.rolled_back_events().is_empty());
}
