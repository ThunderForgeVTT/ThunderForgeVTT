use std::collections::BTreeSet;

use serde_json::json;

use super::*;
use crate::mcp::grant::{McpGrant, Perspective, WorldCapabilities, WorldGrant};

fn grant(worlds: Vec<WorldGrant>) -> McpGrant {
    McpGrant {
        connection_id: Uuid::new_v4(),
        user_id: Uuid::new_v4(),
        client_name: "Claude".into(),
        scopes: BTreeSet::from(["world:read".to_owned()]),
        worlds,
    }
}

fn gm(world: Uuid) -> WorldGrant {
    WorldGrant {
        world_id: world,
        perspective: Perspective::GameMaster,
        actor_id: None,
    }
}

fn character(world: Uuid, actor: Uuid) -> WorldGrant {
    WorldGrant {
        world_id: world,
        perspective: Perspective::Character,
        actor_id: Some(actor),
    }
}

fn reached(world: Uuid, caps: WorldCapabilities, runs_world: bool) -> Reached {
    Reached {
        world_id: world,
        sent: world.to_string(),
        capabilities: caps,
        runs_world,
    }
}

fn players_on(write: bool) -> WorldCapabilities {
    WorldCapabilities::from_flags(true, write, true, false)
}

#[test]
fn ids_are_found_at_any_depth_and_in_lists() {
    let world = Uuid::new_v4();
    let actor = Uuid::new_v4();
    let item = Uuid::new_v4();
    let ids = collect_ids(&json!({
        "worldId": world.to_string(),
        "input": { "actorId": actor.to_string(), "itemIds": [item.to_string()], "title": "x" }
    }));
    assert!(ids.unknown.is_empty(), "{:?}", ids.unknown);
    assert!(ids.known.contains(&(IdKind::World, world)));
    assert!(ids.known.contains(&(IdKind::Actor, actor)));
    assert!(ids.known.contains(&(IdKind::Item, item)));
}

#[test]
fn every_named_kind_resolves() {
    for (name, kind) in ID_KINDS {
        assert_eq!(kind_of(name), Some(*kind), "{name}");
    }
    assert_eq!(kind_of("sceneIds"), Some(IdKind::Scene));
}

#[test]
fn an_unknown_id_argument_refuses_the_call() {
    let ids = collect_ids(&json!({ "tokenId": Uuid::new_v4().to_string() }));
    assert_eq!(ids.unknown, BTreeSet::from(["tokenId".to_owned()]));
    let refused = decide(&grant(vec![]), None, &ids, None, &[]).unwrap_err();
    assert!(refused.message().contains("tokenId"));
}

#[test]
fn an_id_that_is_not_an_id_refuses_too() {
    let ids = collect_ids(&json!({ "worldId": "not-a-uuid" }));
    assert!(ids.unknown.contains("worldId"));
}

#[test]
fn a_world_in_the_grant_passes() {
    let world = Uuid::new_v4();
    let ids = collect_ids(&json!({ "worldId": world.to_string() }));
    let caps = WorldCapabilities::default();
    assert_eq!(
        decide(
            &grant(vec![gm(world)]),
            None,
            &ids,
            None,
            &[reached(world, caps, true)]
        ),
        Ok(())
    );
}

#[test]
fn a_world_outside_the_grant_names_only_the_id_sent() {
    let granted = Uuid::new_v4();
    let other = Uuid::new_v4();
    let ids = collect_ids(&json!({ "worldId": other.to_string() }));
    let refused = decide(
        &grant(vec![gm(granted)]),
        None,
        &ids,
        None,
        &[reached(other, WorldCapabilities::default(), true)],
    )
    .unwrap_err();
    assert_eq!(
        refused.message(),
        format!("refused: {other} is not one of this connection's worlds")
    );
}

#[test]
fn an_id_leading_nowhere_reads_as_outside_the_grant() {
    let ghost = Uuid::new_v4().to_string();
    let ids = collect_ids(&json!({ "actorId": ghost }));
    let refused = decide(&grant(vec![]), None, &ids, Some(&ghost), &[]).unwrap_err();
    assert!(matches!(refused, Refused::OutsideGrant { .. }));
}

#[test]
fn players_are_refused_until_the_game_master_lets_them_connect() {
    let world = Uuid::new_v4();
    let actor = Uuid::new_v4();
    let g = grant(vec![character(world, actor)]);
    let ids = collect_ids(&json!({ "worldId": world.to_string() }));
    let off = reached(world, WorldCapabilities::default(), false);
    assert_eq!(
        decide(&g, None, &ids, None, &[off]),
        Err(Refused::NotAllowedHere)
    );
    let on = reached(world, players_on(false), false);
    assert_eq!(decide(&g, None, &ids, None, &[on]), Ok(()));
}

#[test]
fn players_read_but_do_not_write_until_allowed() {
    let world = Uuid::new_v4();
    let actor = Uuid::new_v4();
    let g = grant(vec![character(world, actor)]);
    let ids = collect_ids(&json!({ "actorId": actor.to_string() }));
    let read_only = reached(world, players_on(false), false);
    assert_eq!(
        decide(
            &g,
            Some("actor"),
            &ids,
            None,
            std::slice::from_ref(&read_only)
        ),
        Err(Refused::WritingNotAllowed)
    );
    assert_eq!(
        Refused::WritingNotAllowed.message(),
        "refused: this world's Game Master has not allowed assistants to write here"
    );
    assert_eq!(decide(&g, None, &ids, None, &[read_only]), Ok(()));
    let writable = reached(world, players_on(true), false);
    assert_eq!(decide(&g, Some("actor"), &ids, None, &[writable]), Ok(()));
}

#[test]
fn game_masters_can_be_turned_off_by_a_co_gm() {
    let world = Uuid::new_v4();
    let ids = collect_ids(&json!({ "worldId": world.to_string() }));
    let off = WorldCapabilities::from_flags(false, false, false, false);
    assert_eq!(
        decide(
            &grant(vec![gm(world)]),
            None,
            &ids,
            None,
            &[reached(world, off, true)]
        ),
        Err(Refused::NotAllowedHere)
    );
}

#[test]
fn a_demoted_game_master_loses_the_game_masters_view() {
    let world = Uuid::new_v4();
    let ids = collect_ids(&json!({ "worldId": world.to_string() }));
    assert_eq!(
        decide(
            &grant(vec![gm(world)]),
            None,
            &ids,
            None,
            &[reached(world, WorldCapabilities::default(), false)]
        ),
        Err(Refused::NotAllowedHere)
    );
}

#[test]
fn a_game_masters_character_connection_writes_only_when_allowed_and_only_its_character() {
    let world = Uuid::new_v4();
    let mine = Uuid::new_v4();
    let npc = Uuid::new_v4();
    let g = grant(vec![character(world, mine)]);
    let own = collect_ids(&json!({ "actorId": mine.to_string() }));
    let other = collect_ids(&json!({ "actorId": npc.to_string() }));

    let reading_only = reached(world, WorldCapabilities::default(), true);
    assert_eq!(
        decide(
            &g,
            Some("actor"),
            &own,
            None,
            std::slice::from_ref(&reading_only)
        ),
        Err(Refused::WritingNotAllowed)
    );
    assert_eq!(decide(&g, None, &other, None, &[reading_only]), Ok(()));

    let allowed = reached(
        world,
        WorldCapabilities::from_flags(false, false, true, true),
        true,
    );
    assert_eq!(
        decide(
            &g,
            Some("actor"),
            &own,
            None,
            std::slice::from_ref(&allowed)
        ),
        Ok(())
    );
    assert_eq!(
        decide(
            &g,
            Some("actor"),
            &other,
            None,
            std::slice::from_ref(&allowed)
        ),
        Err(Refused::NotThisCharacter)
    );
    // Writes of anything but that character, even with it allowed: a lore
    // entry, an item, a new actor (no actorId), or one naming the
    // character beside another.
    let world_only = collect_ids(&json!({ "worldId": world.to_string() }));
    for (kind, ids) in [
        ("lore_entry", &own),
        ("item", &own),
        ("actor", &world_only),
        ("", &own),
    ] {
        assert_eq!(
            decide(&g, Some(kind), ids, None, std::slice::from_ref(&allowed)),
            Err(Refused::NotThisCharacter),
            "{kind}"
        );
    }
    // A picture names its target as an image target, not an actor: the
    // one-character rule is the picture's own (spec 112), and the world's
    // allowance still applies.
    assert_eq!(
        decide(
            &g,
            Some(PICTURE_WRITES),
            &world_only,
            None,
            std::slice::from_ref(&allowed)
        ),
        Ok(())
    );
    assert_eq!(
        decide(
            &g,
            Some(PICTURE_WRITES),
            &world_only,
            None,
            &[reached(
                world,
                WorldCapabilities::from_flags(false, false, true, false),
                true,
            )]
        ),
        Err(Refused::WritingNotAllowed)
    );
    assert_eq!(
        decide(&g, Some("actor:actorId"), &own, None, &[allowed]),
        Ok(())
    );
}

#[test]
fn account_scoped_ids_reach_no_world() {
    let ids = collect_ids(&json!({ "collectionId": Uuid::new_v4().to_string() }));
    assert!(ids.unknown.is_empty());
    assert_eq!(
        decide(&grant(vec![]), Some("actor"), &ids, None, &[]),
        Ok(())
    );
}

#[test]
fn a_bare_id_counts_only_where_the_tool_says_what_it_names() {
    let world = Uuid::new_v4();
    let args = json!({ "id": world.to_string() });
    let ids = collect_tool_ids("world", &args);
    assert!(ids.unknown.is_empty());
    assert!(ids.known.contains(&(IdKind::World, world)));

    let ids = collect_tool_ids(
        "objective",
        &json!({
            "worldId": world.to_string(),
            "id": Uuid::new_v4().to_string(),
        }),
    );
    assert!(ids.unknown.is_empty());
    assert_eq!(ids.known.len(), 2);

    assert!(collect_tool_ids("scene", &args).unknown.contains("id"));
}

#[test]
fn an_edit_conflict_check_reaches_nothing() {
    let ids = collect_ids(&json!({
        "input": {
            "loreEntryId": Uuid::new_v4().to_string(),
            "expectedCurrentRevisionId": Uuid::new_v4().to_string(),
        }
    }));
    assert!(ids.unknown.is_empty());
    assert_eq!(ids.known.len(), 1);
}

/// A name that means one thing to one tool only: `parentId` is a lore
/// entry to `moveLoreEntry`, and unknown (refused) anywhere else; a bare
/// `ids` list names objectives to one tool and tasks to another.
#[test]
fn a_tools_own_id_names_count_for_that_tool_alone() {
    let parent = Uuid::new_v4();
    let entry = Uuid::new_v4();
    let args = json!({ "input": {
        "loreEntryId": entry.to_string(),
        "parentId": parent.to_string(),
    }});
    let ids = collect_tool_ids("moveLoreEntry", &args);
    assert!(ids.unknown.is_empty(), "{ids:?}");
    assert!(ids.known.contains(&(IdKind::LoreEntry, parent)));
    assert!(
        collect_tool_ids("updateLoreEntry", &args)
            .unknown
            .contains("parentId")
    );

    let objective = Uuid::new_v4();
    let ids = collect_tool_ids(
        "reorderObjectives",
        &json!({ "worldId": Uuid::new_v4().to_string(), "ids": [objective.to_string()] }),
    );
    assert!(ids.known.contains(&(IdKind::Objective, objective)));
    let ids = collect_tool_ids(
        "reorderObjectiveTasks",
        &json!({ "objectiveId": objective.to_string(), "ids": [Uuid::new_v4().to_string()] }),
    );
    assert_eq!(
        ids.known.iter().filter(|(k, _)| *k == IdKind::Task).count(),
        1
    );
    assert_eq!(
        tool_kind_of("updateItemEffect", "effectId"),
        Some(IdKind::ItemEffect)
    );
    assert_eq!(
        tool_kind_of("updateAbilityEffect", "effectId"),
        Some(IdKind::AbilityEffect)
    );
    assert_eq!(tool_kind_of("createLoreEntry", "effectId"), None);
}

/// Spec 118: a `jobId` is a D&D Beyond import to its tools (spec 119 adds
/// the plan), and still a picture job everywhere else.
#[test]
fn a_dndbeyond_job_id_is_not_a_picture_job() {
    for tool in [
        "dndBeyondImportJob",
        "dndBeyondImportReview",
        "dndBeyondImportPlan",
        "acceptDndBeyondImport",
        "cancelDndBeyondImport",
    ] {
        assert_eq!(
            tool_kind_of(tool, "jobId"),
            Some(IdKind::DndBeyondJob),
            "{tool}"
        );
    }
    assert_eq!(
        tool_kind_of("cancelImageGeneration", "jobId"),
        Some(IdKind::ImageJob)
    );
}

/// Spec 119 T090: `stagedContent`'s `playerId` filters the queue of the
/// world its `worldId` reaches; it reaches no world itself, and the
/// resolver keeps a Player to their own pieces. Anywhere else it is unknown.
#[test]
fn a_staged_content_player_id_reaches_no_world() {
    let (world, player) = (Uuid::new_v4(), Uuid::new_v4());
    let ids = collect_tool_ids(
        "stagedContent",
        &json!({ "worldId": world.to_string(), "playerId": player.to_string() }),
    );
    assert!(ids.unknown.is_empty(), "{ids:?}");
    assert!(ids.known.contains(&(IdKind::World, world)));
    assert!(ids.known.contains(&(IdKind::AccountScoped, player)));
    assert!(
        collect_tool_ids("worldActors", &json!({ "playerId": player.to_string() }))
            .unknown
            .contains("playerId")
    );
}

/// A revision or an effect leads to the world of its entry or its parent.
#[tokio::test]
async fn revisions_and_effects_lead_to_their_parents_world() {
    use crate::test_support::pg::{
        insert_test_lore_entry, insert_test_user, insert_test_world, test_db,
    };
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let entry = insert_test_lore_entry(&mut db, world, user);
    let mut conn = crate::db::acquire(&crate::test_support::test_app_state().pg)
        .await
        .expect("db");
    let revision = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_revisions
           (id, lore_entry_id, content_markdown, author_id, created_at)
         VALUES ($1, $2, 'A draft.', $3, $4)",
        revision,
        entry,
        user,
        chrono::Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await
    .expect("a revision");
    assert_eq!(
        world_of(&mut conn, IdKind::LoreRevision, revision)
            .await
            .unwrap(),
        Some(world)
    );
    for kind in [
        IdKind::LoreRevision,
        IdKind::ItemEffect,
        IdKind::AbilityEffect,
    ] {
        assert_eq!(
            world_of(&mut conn, kind, Uuid::new_v4()).await.unwrap(),
            None
        );
    }
}

/// Spec 117 (research R3): an id a resolver confines to the call's world
/// does not reach on its own, for that tool only.
#[test]
fn an_id_confined_to_the_named_world_does_not_reach() {
    let world = Uuid::new_v4();
    let entry = Uuid::new_v4();
    let args = json!({ "worldId": world.to_string(), "id": entry.to_string() });
    let ids = collect_tool_ids("loreEntryById", &args);
    assert_eq!(ids.known, BTreeSet::from([(IdKind::World, world)]));
    assert!(ids.unknown.is_empty(), "{:?}", ids.unknown);

    let args = json!({ "worldId": world.to_string(), "ids": [entry.to_string()] });
    let ids = collect_tool_ids("loreEntriesByIds", &args);
    assert_eq!(ids.known, BTreeSet::from([(IdKind::World, world)]));
    assert!(ids.unknown.is_empty());

    // The same name on another tool still reaches, or is refused unknown.
    let args = json!({ "loreEntryId": entry.to_string() });
    assert!(
        collect_tool_ids("loreEntryRelationships", &args)
            .known
            .contains(&(IdKind::LoreEntry, entry))
    );
    let args = json!({ "worldId": world.to_string(), "loreEntryId": entry.to_string() });
    assert_eq!(
        collect_tool_ids("loreEntrySection", &args).known,
        BTreeSet::from([(IdKind::World, world)])
    );
}

/// `rollBackActor`'s `toImportId` is an actor's import: it reaches its
/// actor's world, beside the `actorId`; anywhere else the name is unknown.
#[test]
fn a_rollback_import_id_reaches_its_actors_world() {
    let (actor, import) = (Uuid::new_v4(), Uuid::new_v4());
    let ids = collect_tool_ids(
        "rollBackActor",
        &json!({ "actorId": actor.to_string(), "toImportId": import.to_string() }),
    );
    assert!(ids.unknown.is_empty(), "{ids:?}");
    assert!(ids.known.contains(&(IdKind::Actor, actor)));
    assert!(ids.known.contains(&(IdKind::ActorImport, import)));
    let elsewhere = collect_tool_ids("updateActor", &json!({ "toImportId": import.to_string() }));
    assert!(elsewhere.unknown.contains("toImportId"), "{elsewhere:?}");
    assert!(GAME_MASTER_ONLY.contains(&"rollBackActor"));
    assert_eq!(
        Refused::GameMasterOnly {
            doing: "roll a character back"
        }
        .message(),
        "refused: only the world's Game Master's own assistant may roll a character back"
    );
}

// ── Spec 125 T015 (research D13, contracts/graphql.md) ─────────────────

/// A share of a made-up connection by `sharer` with `world`, and one request
/// through it by `asker`: (share, request).
async fn a_share_and_a_request(
    conn: &mut sqlx::PgConnection,
    sharer: Uuid,
    asker: Uuid,
    world: Uuid,
) -> (Uuid, Uuid) {
    let share = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO connection_shares
           (id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, targets,
            created_by, updated_by)
         VALUES ($1, 'local_ai', $2, $3, $4, 'A', 'waits_for_approval', 'own_characters', $4, $4)",
        share,
        Uuid::now_v7(),
        world,
        sharer,
    )
    .execute(&mut *conn)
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
        asker,
        Uuid::now_v7(),
    )
    .execute(&mut *conn)
    .await
    .expect("a request");
    (share, request)
}

#[test]
fn share_and_shared_request_and_connection_ids_are_known_kinds() {
    assert_eq!(kind_of("shareId"), Some(IdKind::ConnectionShare));
    assert_eq!(kind_of("sharedRequestId"), Some(IdKind::SharedRequest));
    assert_eq!(kind_of("connectionId"), Some(IdKind::OwnConnection));
    assert!(is_personal(IdKind::SharedRequest));
    assert!(!is_personal(IdKind::ConnectionShare));
}

#[tokio::test]
async fn a_share_id_reaches_its_shares_world() {
    use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
    let mut db = test_db();
    let sharer = insert_test_user(&mut db);
    let asker = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, sharer);
    let mut conn = crate::db::acquire(&crate::test_support::test_app_state().pg)
        .await
        .expect("db");
    let (share, _) = a_share_and_a_request(&mut conn, sharer, asker, world).await;
    assert_eq!(
        world_of(&mut conn, IdKind::ConnectionShare, share)
            .await
            .unwrap(),
        Some(world)
    );
    // Anyone may name it (members see shares exist): the resolver decides.
    let ids = collect_ids(&json!({ "shareId": share.to_string() }));
    assert_eq!(
        resolve(&mut conn, asker, &ids).await.unwrap(),
        Ok(std::collections::BTreeMap::from([(
            world,
            share.to_string()
        )]))
    );
}

#[tokio::test]
async fn a_shared_request_id_reaches_only_for_its_sharer_and_reads_as_unknown_to_anyone_else() {
    use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
    let mut db = test_db();
    let sharer = insert_test_user(&mut db);
    let asker = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, sharer);
    let mut conn = crate::db::acquire(&crate::test_support::test_app_state().pg)
        .await
        .expect("db");
    let (_, request) = a_share_and_a_request(&mut conn, sharer, asker, world).await;
    let theirs = collect_ids(&json!({ "sharedRequestId": request.to_string() }));
    assert_eq!(
        resolve(&mut conn, sharer, &theirs).await.unwrap(),
        Ok(std::collections::BTreeMap::from([(
            world,
            request.to_string()
        )]))
    );
    // The asker, and anyone else: word for word what a random id gets.
    let random = Uuid::now_v7();
    let nothing = collect_ids(&json!({ "sharedRequestId": random.to_string() }));
    for someone in [asker, Uuid::now_v7()] {
        let refused = resolve(&mut conn, someone, &theirs)
            .await
            .unwrap()
            .unwrap_err();
        let unknown = resolve(&mut conn, someone, &nothing)
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(
            Refused::OutsideGrant { sent: refused }
                .message()
                .replace(&request.to_string(), "<id>"),
            Refused::OutsideGrant { sent: unknown }
                .message()
                .replace(&random.to_string(), "<id>"),
        );
    }
}

#[tokio::test]
async fn a_connection_id_is_skipped_by_reach() {
    let mut conn = crate::db::acquire(&crate::test_support::test_app_state().pg)
        .await
        .expect("db");
    let ids = collect_ids(&json!({ "input": { "connectionId": Uuid::now_v7().to_string() } }));
    assert!(ids.unknown.is_empty());
    assert_eq!(
        resolve(&mut conn, Uuid::now_v7(), &ids).await.unwrap(),
        Ok(std::collections::BTreeMap::new())
    );
}
