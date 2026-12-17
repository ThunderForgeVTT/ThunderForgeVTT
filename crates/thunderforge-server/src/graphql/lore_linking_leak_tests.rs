//! Spec 113 SC-004 (T050): nothing this feature answers a player names what
//! the Game Master keeps to themselves.
//!
//! One world holds a hidden entry with an alias, a world relationship type
//! and a relationship kept to the Game Master, beside visible entries that
//! mention the hidden one. Everything a player can ask of linking,
//! proposals, previews, relationships, the graph, the types and the import
//! is read as that player, printed whole, and searched for the secrets.

use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::graphql::lore_autolink::lore_auto_links_impl;
use crate::graphql::lore_import::{
    ImportLorePageInput, import_lore_page_impl, lore_import_source_impl,
};
use crate::graphql::lore_link_proposals::lore_link_proposals_impl;
use crate::graphql::lore_relationship_types::{
    create_lore_relationship_type_impl, world_lore_relationship_types_impl,
};
use crate::graphql::lore_relationships::{
    AddLoreRelationshipInput, add_lore_relationship_impl, lore_entry_relationships_impl,
    world_lore_graph_impl,
};
use crate::graphql::lore_wiki::{add_lore_alias_impl, lore_link_preview_impl};
use crate::graphql::mutations_lore::{CreateLoreEntryInput, create_lore_entry_impl};
use crate::state::AppState;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;
use crate::world_events::EVENT_CODE_LORE_CHANGED;

const SECRETS: [&str; 5] = [
    "Hollow King",
    "Pale Lord",
    "secretly serves",
    "bought by",
    "The Smugglers",
];

async fn entry(
    state: &AppState,
    gm: Uuid,
    world: Uuid,
    title: &str,
    text: &str,
    hidden: bool,
) -> Uuid {
    create_lore_entry_impl(
        state,
        gm,
        false,
        CreateLoreEntryInput {
            world_id: world,
            title: title.into(),
            content: Some(text.into()),
            hidden: Some(hidden),
        },
    )
    .await
    .expect("create")
    .id
}

fn relate(
    source: Uuid,
    target: Uuid,
    kind: &str,
    gm_only: Option<bool>,
) -> AddLoreRelationshipInput {
    AddLoreRelationshipInput {
        source_entry_id: source,
        target_entry_id: target,
        relationship_type: kind.into(),
        reversed: false,
        note: None,
        gm_only,
    }
}

fn assert_clean(what: &str, printed: &str) {
    for secret in SECRETS {
        assert!(
            !printed.contains(secret),
            "{what} names \"{secret}\" to a player: {printed}"
        );
    }
}

#[tokio::test]
async fn a_player_reads_nothing_the_game_master_keeps() {
    let state = test_app_state();
    let mut db = test_db();
    let gm_id = insert_test_user(&mut db);
    let player_id = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm_id);
    insert_test_world_member(&mut db, world, gm_id, "Owner");
    insert_test_world_member(&mut db, world, player_id, "Player");
    let gm = Viewer::caller(gm_id, false);
    let player = Viewer::caller(player_id, false);

    let king = entry(
        &state,
        gm_id,
        world,
        "The Hollow King",
        "Sleeps below.",
        true,
    )
    .await;
    add_lore_alias_impl(&state, gm_id, false, king, "Pale Lord")
        .await
        .expect("alias");
    let smugglers = entry(&state, gm_id, world, "The Smugglers", "Night trade.", true).await;
    let town = entry(
        &state,
        gm_id,
        world,
        "Millbrook",
        "A quiet town on the river.",
        false,
    )
    .await;
    let mayor = entry(
        &state,
        gm_id,
        world,
        "Mayor Tobin",
        "Runs Millbrook.",
        false,
    )
    .await;

    let secret_type = create_lore_relationship_type_impl(
        &state,
        gm,
        world,
        "secretly serves",
        Some("secretly served by"),
        false,
    )
    .await
    .expect("type");
    let bought =
        create_lore_relationship_type_impl(&state, gm, world, "bought by", Some("bought"), false)
            .await
            .expect("type");
    add_lore_relationship_impl(&state, gm, relate(mayor, king, &secret_type.key, None))
        .await
        .expect("to a hidden entry");
    add_lore_relationship_impl(&state, gm, relate(mayor, town, &bought.key, Some(true)))
        .await
        .expect("kept to the GM");
    add_lore_relationship_impl(&state, gm, relate(mayor, smugglers, "ally_of", None))
        .await
        .expect("to another hidden entry");
    add_lore_relationship_impl(&state, gm, relate(mayor, town, "located_in", None))
        .await
        .expect("an ordinary one");

    // The visible entries' own text names no secret, so whatever below
    // does is the feature's answer leaking it.
    let links = lore_auto_links_impl(&state, player, town).await;
    assert_clean("loreAutoLinks", &format!("{links:?}"));

    let proposals = lore_link_proposals_impl(&state, player, world).await;
    assert!(proposals.is_err(), "proposals are the Game Master's");

    for target in [king, smugglers] {
        let preview = lore_link_preview_impl(&state, player, world, target).await;
        assert_clean("loreLinkPreview", &format!("{preview:?}"));
    }

    for about in [mayor, town] {
        let rels = lore_entry_relationships_impl(&state, player, about)
            .await
            .expect("visible entry");
        assert_clean("loreEntryRelationships", &format!("{rels:?}"));
        assert_eq!(rels.len(), 1, "only the ordinary one: {rels:?}");
        assert!(rels.iter().all(|r| r.relationship.gm_only.is_none()));
    }
    assert!(
        lore_entry_relationships_impl(&state, player, king)
            .await
            .map(|r| r.is_empty())
            .unwrap_or(true)
    );

    let graph = world_lore_graph_impl(&state, player, world)
        .await
        .expect("graph");
    assert_clean("worldLoreGraph", &format!("{graph:?}"));
    assert_eq!(graph.edges.len(), 1);

    let types = world_lore_relationship_types_impl(&state, player, world, true)
        .await
        .expect("types");
    assert_clean("worldLoreRelationshipTypes", &format!("{types:?}"));

    let import = import_lore_page_impl(
        &state,
        player,
        ImportLorePageInput {
            world_id: world,
            source: "wiki".into(),
            path: "/the-hollow-king".into(),
            title: "The Hollow King".into(),
            content: "x".into(),
            parent_path: None,
            hidden: false,
            tags: Vec::new(),
            aliases: Vec::new(),
            kind: None,
        },
    )
    .await;
    assert!(import.is_err(), "a player imports nothing");
    let source = lore_import_source_impl(&state, player, world, "wiki", "/a").await;
    assert!(source.is_err());

    // Every lore-changed event this world recorded either is not for
    // players or names only what they may see; none carries words.
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let events: Vec<(Option<serde_json::Value>,)> = sqlx::query_as(
        "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = $2",
    )
    .bind(world)
    .bind(EVENT_CODE_LORE_CHANGED)
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert!(!events.is_empty());
    for (payload,) in &events {
        assert_clean("a lore-changed event", &format!("{payload:?}"));
        let reaches =
            crate::lore_events::reaches_player(&mut conn, player_id, false, payload.as_ref()).await;
        if reaches {
            let printed = payload
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            for hidden in [king, smugglers] {
                assert!(
                    !printed.contains(&hidden.to_string()),
                    "an event reaching a player names a hidden entry: {printed}"
                );
            }
        }
    }
}
