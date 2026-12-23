//! Spec 121 (G4, G6): what reach lets through on the resolver's word is
//! proven confined at the MCP level.
//!
//! - G4: tools that reach no world (an account's compendium and collection,
//!   the assistant's own worlds, the person filter on staged content) give
//!   nothing of another person's.
//! - G6: every id reach's tables say "reaches nothing" (`TOOL_NOT_REACHING`,
//!   `NOT_REACHING`), sent from another world beside the granted `worldId`,
//!   gives nothing of that world. A table entry with no case here fails.

use std::collections::BTreeSet;

use async_graphql::{EmptySubscription, Schema};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::combat::fixtures::pg::table;
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldCapabilities, WorldGrant};
use crate::mcp::reach::{NOT_REACHING, TOOL_NOT_REACHING};
use crate::mcp::scopes::SCOPES;
use crate::mcp::tools::server::ToolError;
use crate::mcp::tools::{McpSurface, build_request};
use crate::test_support::pg::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

type CoreSchema = Schema<QueryRoot, MutationRoot, EmptySubscription>;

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

    /// The answer, or the refusal or error as text: either way, what the
    /// assistant would read.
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
            .map_err(|e: ToolError| e.to_string())
    }
}

fn every_scope() -> BTreeSet<String> {
    SCOPES.iter().map(|(s, _)| (*s).to_owned()).collect()
}

fn game_master(user: Uuid, world: Uuid) -> McpGrant {
    game_master_on(Uuid::new_v4(), user, world)
}

fn game_master_on(connection_id: Uuid, user: Uuid, world: Uuid) -> McpGrant {
    McpGrant {
        connection_id,
        user_id: user,
        client_name: "Confinement test".into(),
        scopes: every_scope(),
        worlds: vec![WorldGrant {
            world_id: world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
    }
}

fn text(answer: &Result<Value, String>) -> String {
    match answer {
        Ok(value) => value.to_string(),
        Err(e) => e.clone(),
    }
}

/// G4: another person's compendium, collection and worlds, and another
/// player's staged pieces, give an assistant nothing.
#[tokio::test]
async fn account_scoped_ids_of_another_person_give_nothing() {
    let h = Harness::new();
    let state = test_app_state();
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let mut db = test_db();
    let me = insert_test_user(&mut db);
    let granted = insert_test_world(&mut db, me);
    insert_test_world_member(&mut db, granted, me, "Owner");
    let mine_not_granted = insert_test_world(&mut db, me);
    insert_test_world_member(&mut db, mine_not_granted, me, "Owner");
    let other = insert_test_user(&mut db);
    let theirs = insert_test_world(&mut db, other);
    insert_test_world_member(&mut db, theirs, other, "Owner");

    // Their shelf: a collection holding one entry.
    let tag = Uuid::new_v4().simple().to_string();
    let shelf_title = format!("Shelf{tag}");
    let secret = format!("Secret{tag}");
    let shelf =
        crate::compendium::collections::create_collection_pg(&mut pg, other, &shelf_title, "dnd5e")
            .await
            .unwrap()
            .id;
    crate::compendium::collections::write_entry_pg(
        &mut pg,
        other,
        shelf,
        "spell",
        &secret,
        crate::library::deltas::Content::Prose("Words.".into()),
    )
    .await
    .unwrap();

    // A real connection, since `assistantWorlds` reads the connection's own
    // worlds; theirs has one too, of their world.
    let mine = super::staged_adopt_tests::connection(&mut pg, me).await;
    let their_connection = super::staged_adopt_tests::connection(&mut pg, other).await;
    for (connection, world) in [(mine, granted), (their_connection, theirs)] {
        sqlx::query!(
            "INSERT INTO assistant_connection_worlds (connection_id, world_id, perspective)
             VALUES ($1, $2, 'game_master')",
            connection,
            world,
        )
        .execute(&mut *pg)
        .await
        .unwrap();
    }
    let grant = game_master_on(mine, me, granted);
    let mut leaks = Vec::new();
    for (tool, args) in [
        ("compendium", json!({ "id": shelf })),
        ("compendiumEntries", json!({ "compendiumId": shelf })),
    ] {
        let answer = h.call(&grant, tool, args).await;
        let said = text(&answer);
        if said.contains(&shelf_title) || said.contains(&secret) {
            leaks.push(format!("{tool}: {said}"));
        }
    }
    let written = h
        .call(
            &grant,
            "writeShelfCollectionEntry",
            json!({ "collectionId": shelf, "kind": "spell", "name": format!("Planted{tag}") }),
        )
        .await;
    assert!(
        written.is_err(),
        "wrote into another's collection: {written:?}"
    );
    let names: Vec<String> = crate::compendium::store::entries_for_pg(&mut pg, other, shelf, None)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, vec![secret.clone()], "their collection changed");

    // The assistant's worlds are the grant's, not the person's others and
    // not anyone else's.
    let worlds = text(&h.call(&grant, "assistantWorlds", json!({})).await);
    assert!(worlds.contains(&granted.to_string()), "{worlds}");
    for outside in [mine_not_granted, theirs] {
        if worlds.contains(&outside.to_string()) {
            leaks.push(format!("assistantWorlds names {outside}: {worlds}"));
        }
    }
    assert!(leaks.is_empty(), "{leaks:#?}");
}

/// G4: a player's assistant filtering the staged queue by another player
/// gets none of that player's pieces.
#[tokio::test]
async fn another_players_staged_pieces_stay_theirs() {
    let h = Harness::new();
    let state = test_app_state();
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut test_db());
    crate::graphql::assistants::set_capabilities(
        &mut pg,
        t.world_id,
        t.gm,
        WorldCapabilities::from_flags(true, true, true, true),
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let theirs = format!("Theirs{}", Uuid::new_v4().simple());
    super::player_leak_tests::stage(&mut pg, &t, t.stranger, &theirs).await;
    let grant = McpGrant {
        connection_id: Uuid::new_v4(),
        user_id: t.player,
        client_name: "Confinement test".into(),
        scopes: every_scope(),
        worlds: vec![WorldGrant {
            world_id: t.world_id,
            perspective: Perspective::Character,
            actor_id: Some(t.aria_actor),
        }],
    };
    for args in [
        json!({ "worldId": t.world_id, "playerId": t.stranger }),
        json!({ "worldId": t.world_id }),
    ] {
        let said = text(&h.call(&grant, "stagedContent", args.clone()).await);
        assert!(!said.contains(&theirs), "{args}: {said}");
    }
}

/// A lore entry in `world` titled and written `words`, with one revision
/// that is its current one.
async fn lore_with_revision(
    pg: &mut sqlx::PgConnection,
    world: Uuid,
    by: Uuid,
    words: &str,
) -> (Uuid, Uuid) {
    let entry = insert_test_lore_entry(&mut test_db(), world, by);
    let revision = Uuid::now_v7();
    let text = format!("## {words}\n\n{words}\n");
    sqlx::query!(
        "INSERT INTO world_lore_revisions (id, lore_entry_id, content_markdown, author_id)
         VALUES ($1, $2, $3, $4)",
        revision,
        entry,
        text,
        by,
    )
    .execute(&mut *pg)
    .await
    .unwrap();
    sqlx::query!(
        "UPDATE world_lore_entries SET title = $2, content = $3, current_revision_id = $4
          WHERE id = $1",
        entry,
        words,
        text,
        revision,
    )
    .execute(&mut *pg)
    .await
    .unwrap();
    (entry, revision)
}

/// G6: every id reach trusts to the resolver, sent from another world of
/// the same Game Master beside the granted world, gives nothing of it.
#[tokio::test]
async fn ids_that_reach_nothing_give_nothing_of_another_world() {
    let h = Harness::new();
    let state = test_app_state();
    let mut pg = crate::db::acquire(&state.pg).await.unwrap();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let granted = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, granted, gm, "Owner");
    let other = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, other, gm, "Owner");
    let their_player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, other, their_player, "Player");

    let marker = format!("ELSEWHERE{}", Uuid::new_v4().simple());
    let (here, here_revision) = lore_with_revision(&mut pg, granted, gm, "Here").await;
    let (there, there_revision) = lore_with_revision(&mut pg, other, gm, &marker).await;
    let their_member = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
        other,
        their_player,
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap();

    // Spec 123: the other world registered in a Discord server, in a
    // channel, under the marker's name; the companion reports the server.
    // The feature is on for this thread, so the Discord tools answer.
    let _discord = crate::settings::test_env::thread_env_scope(&[(
        "THUNDERFORGE_FEATURE_DISCORD_COMPANION",
        Some("true"),
    )]);
    let (guild, channel) = (
        crate::discord::fixtures::snowflake(),
        crate::discord::fixtures::snowflake(),
    );
    sqlx::query!("UPDATE worlds SET name = $2 WHERE id = $1", other, marker)
        .execute(&mut *pg)
        .await
        .unwrap();
    sqlx::query!(
        "INSERT INTO discord_registrations (world_id, guild_id, channel_id, registered_by)
         VALUES ($1, $2, $3, $4)",
        other,
        guild,
        channel,
        gm,
    )
    .execute(&mut *pg)
    .await
    .unwrap();
    let mut server = crate::discord::fixtures::guild(&["table"], &[]);
    server.id = guild.clone();
    server.channels[0].id = channel.clone();
    crate::discord::fixtures::report(&server).await;

    // Spec 126: the other world's ability, which the other world has
    // marked "needs a ruling" under the marker's note.
    let their_ability = crate::test_support::pg::insert_test_ability(&mut db, other, gm);
    crate::rules::marks::set_mark_pg(
        &mut pg,
        other,
        "ability",
        &their_ability.to_string(),
        Some(&marker),
        gm,
        false,
    )
    .await
    .unwrap();

    let grant = game_master(gm, granted);
    // (tool, the argument under test, the call). `TOOL_NOT_REACHING`
    // entries by tool and key; `NOT_REACHING` names by tool "*".
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "loreEntryById",
            "id",
            json!({ "worldId": granted, "id": there }),
        ),
        (
            "loreEntryIndex",
            "parentId",
            json!({ "worldId": granted, "parentId": there }),
        ),
        (
            "loreEntriesByIds",
            "ids",
            json!({ "worldId": granted, "ids": [there] }),
        ),
        (
            "loreRevisionDiff",
            "fromRevisionId",
            json!({ "worldId": granted, "fromRevisionId": there_revision }),
        ),
        (
            "loreRevisionDiff",
            "toRevisionId",
            json!({ "worldId": granted, "fromRevisionId": here_revision, "toRevisionId": there_revision }),
        ),
        (
            "loreEntrySection",
            "loreEntryId",
            json!({ "worldId": granted, "loreEntryId": there, "heading": marker }),
        ),
        (
            "setPlayerCharacterBinding",
            "worldMemberId",
            json!({ "worldId": granted, "worldMemberId": their_member }),
        ),
        (
            "updateLoreEntry",
            "expectedCurrentRevisionId",
            json!({ "input": { "loreEntryId": here, "title": "Here, again", "expectedCurrentRevisionId": there_revision } }),
        ),
        (
            "applyLoreLinkProposals",
            "expectedRevisionId",
            json!({ "worldId": granted, "decisions": [{
                "sourceEntryId": here, "expectedRevisionId": there_revision,
                "acceptTargetIds": [], "rejectTargetIds": []
            }] }),
        ),
        (
            "worldDiscordConnection",
            "guildId",
            json!({ "worldId": granted, "guildId": guild }),
        ),
        (
            "registerDiscordServer",
            "channelId",
            json!({ "worldId": granted, "guildId": guild, "channelId": channel }),
        ),
        (
            "editLoreEntry",
            "baseRevisionId",
            json!({ "input": {
                "loreEntryId": here, "baseRevisionId": there_revision, "dryRun": true,
                "replacements": [{ "oldText": "Here", "newText": marker }]
            } }),
        ),
        (
            "setRulesMark",
            "entryId",
            json!({ "worldId": granted, "entryKind": "ability", "entryId": their_ability }),
        ),
        (
            "clearRulesMark",
            "entryId",
            json!({ "worldId": granted, "entryKind": "ability", "entryId": their_ability }),
        ),
    ];

    // Every entry of both tables has a case: a new one without fails here.
    // `gameSystemId` is a game system's name (`dnd5e`), never a row of a
    // world, so there is nothing of another world for it to find.
    let covered: BTreeSet<(&str, &str)> = cases.iter().map(|(t, k, _)| (*t, *k)).collect();
    let mut missing = Vec::new();
    for (tool, key) in TOOL_NOT_REACHING {
        if !covered.contains(&(*tool, *key)) {
            missing.push(format!("{tool}.{key}"));
        }
    }
    for name in NOT_REACHING {
        if *name != "gameSystemId" && !covered.iter().any(|(_, k)| k == name) {
            missing.push((*name).to_owned());
        }
    }
    assert!(missing.is_empty(), "no case for: {missing:?}");

    let mut leaks = Vec::new();
    for (tool, key, args) in cases {
        let answer = h.call(&grant, tool, args).await;
        let said = text(&answer);
        if said.contains(&marker) {
            leaks.push(format!("{tool}.{key}: {said}"));
        }
        // The mark is the granted world's own: the tool runs.
        if tool.ends_with("RulesMark") && answer.is_err() {
            leaks.push(format!("{tool}.{key}: refused its own world: {said}"));
        }
        if tool == "setPlayerCharacterBinding" && answer.is_ok() {
            leaks.push(format!(
                "{tool}.{key}: bound another world's member: {said}"
            ));
        }
    }
    // Nothing in the other world changed.
    let theirs = sqlx::query!(
        "SELECT title, current_revision_id FROM world_lore_entries WHERE id = $1",
        there,
    )
    .fetch_one(&mut *pg)
    .await
    .unwrap();
    assert_eq!(theirs.title, marker);
    assert_eq!(theirs.current_revision_id, Some(there_revision));
    let their_marks = crate::rules::coverage::marks_pg(&mut pg, other)
        .await
        .unwrap();
    let their_mark = ("ability".to_owned(), their_ability.to_string());
    assert_eq!(their_marks.get(&their_mark), Some(&marker));
    assert_eq!(their_marks.len(), 1, "{their_marks:?}");
    assert!(leaks.is_empty(), "{leaks:#?}");
}
