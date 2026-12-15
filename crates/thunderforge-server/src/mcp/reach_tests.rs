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
