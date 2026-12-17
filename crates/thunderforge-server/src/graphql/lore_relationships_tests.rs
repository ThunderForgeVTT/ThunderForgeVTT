//! Spec 113 US3 (T032): relationships between entries, and a world's types.

use super::*;
use crate::graphql::lore_relationship_types::{
    create_lore_relationship_type_impl, delete_lore_relationship_type_impl,
    retire_lore_relationship_type_impl, update_lore_relationship_type_impl,
    world_lore_relationship_types_impl,
};
use crate::graphql::mutations_lore::{
    CreateLoreEntryInput, create_lore_entry_impl, delete_lore_entry_impl,
};
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::{pool_of_one, test_app_state};

struct Table {
    gm: Uuid,
    player: Uuid,
    world: Uuid,
}

fn table() -> Table {
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let player = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "Owner");
    insert_test_world_member(&mut db, world, player, "Player");
    Table { gm, player, world }
}

async fn entry(state: &AppState, t: &Table, title: &str, hidden: bool) -> Uuid {
    create_lore_entry_impl(
        state,
        t.gm,
        false,
        CreateLoreEntryInput {
            world_id: t.world,
            title: title.into(),
            content: None,
            hidden: Some(hidden),
        },
    )
    .await
    .expect("create")
    .id
}

fn add(source: Uuid, target: Uuid, kind: &str) -> AddLoreRelationshipInput {
    AddLoreRelationshipInput {
        source_entry_id: source,
        target_entry_id: target,
        relationship_type: kind.into(),
        reversed: false,
        note: None,
        gm_only: None,
    }
}

#[test]
fn both_ways_pairs_are_stored_one_way() {
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    assert_eq!(stored_pair(b, a, true, false), (a, b));
    assert_eq!(stored_pair(a, b, false, true), (b, a));
    assert_eq!(stored_pair(b, a, false, false), (b, a));
}

#[tokio::test]
async fn relationships_read_both_ways_and_refuse_duplicates_and_self() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let gm = Viewer::caller(t.gm, false);
    let hesk = entry(&state, &t, "Mother Hesk", false).await;
    let order = entry(&state, &t, "The Order", false).await;
    let wren = entry(&state, &t, "Wren", false).await;

    let member = add_lore_relationship_impl(&state, gm, add(hesk, order, "member_of"))
        .await
        .unwrap();
    assert_eq!(member.relationship_type.forward, "member of");
    assert_eq!(member.gm_only, Some(false));
    let again = add_lore_relationship_impl(&state, gm, add(hesk, order, "member_of")).await;
    assert!(again.unwrap_err().message.contains("already exists"));
    let selfish = add_lore_relationship_impl(&state, gm, add(hesk, hesk, "ally_of")).await;
    assert!(selfish.unwrap_err().message.contains("itself"));

    // "Wren is a child of Mother Hesk": stored as parent_of, Hesk first.
    let child = add_lore_relationship_impl(
        &state,
        gm,
        AddLoreRelationshipInput {
            reversed: true,
            note: Some("  adopted ".into()),
            ..add(wren, hesk, "parent_of")
        },
    )
    .await
    .unwrap();
    assert_eq!(child.source.id, hesk);
    assert_eq!(child.note.as_deref(), Some("adopted"));
    // Both ways, either order: one row.
    add_lore_relationship_impl(&state, gm, add(order, wren, "enemy_of"))
        .await
        .unwrap();
    let mirrored = add_lore_relationship_impl(&state, gm, add(wren, order, "enemy_of")).await;
    assert!(mirrored.is_err(), "the same both-ways pair twice");

    let from_hesk = lore_entry_relationships_impl(&state, gm, hesk)
        .await
        .unwrap();
    let words: Vec<&str> = from_hesk.iter().map(|r| r.wording.as_str()).collect();
    assert_eq!(words, vec!["member of", "parent of"]);
    let from_order = lore_entry_relationships_impl(&state, gm, order)
        .await
        .unwrap();
    let words: Vec<&str> = from_order.iter().map(|r| r.wording.as_str()).collect();
    assert_eq!(words, vec!["enemy of", "has member"]);
    let from_wren = lore_entry_relationships_impl(&state, gm, wren)
        .await
        .unwrap();
    assert!(
        from_wren
            .iter()
            .any(|r| r.wording == "child of" && r.other.id == hesk)
    );

    let changed = update_lore_relationship_impl(&state, gm, member.id, Some("sworn".into()), None)
        .await
        .unwrap();
    assert_eq!(changed.note.as_deref(), Some("sworn"));
    assert!(
        remove_lore_relationship_impl(&state, gm, member.id)
            .await
            .unwrap()
    );

    // Deleting an entry takes its relationships.
    delete_lore_entry_impl(&state, t.gm, false, wren)
        .await
        .unwrap();
    let graph = world_lore_graph_impl(&state, gm, t.world).await.unwrap();
    assert!(graph.edges.is_empty(), "{:?}", graph.edges);
}

#[tokio::test]
async fn players_see_neither_gm_only_relationships_nor_hidden_ends() {
    let state = test_app_state();
    let t = table();
    let gm = Viewer::caller(t.gm, false);
    let player = Viewer::caller(t.player, false);
    let hesk = entry(&state, &t, "Mother Hesk", false).await;
    let order = entry(&state, &t, "The Order", false).await;
    let vault = entry(&state, &t, "The Sealed Vault", true).await;
    let sworn = create_lore_relationship_type_impl(
        &state,
        gm,
        t.world,
        "sworn to",
        Some("holds the oath of"),
        false,
    )
    .await
    .unwrap();
    add_lore_relationship_impl(&state, gm, add(hesk, order, "member_of"))
        .await
        .unwrap();
    add_lore_relationship_impl(
        &state,
        gm,
        AddLoreRelationshipInput {
            gm_only: Some(true),
            note: Some("secretly".into()),
            ..add(hesk, order, &sworn.key)
        },
    )
    .await
    .unwrap();
    add_lore_relationship_impl(&state, gm, add(vault, order, "located_in"))
        .await
        .unwrap();

    let graph = world_lore_graph_impl(&state, player, t.world)
        .await
        .unwrap();
    assert_eq!(graph.edges.len(), 1);
    assert!(graph.edges[0].gm_only.is_none(), "the flag is the GM's");
    assert!(graph.nodes.iter().all(|n| n.entry.id != vault));
    assert!(graph.types.iter().all(|t| t.forward != "sworn to"));
    let types = world_lore_relationship_types_impl(&state, player, t.world, false)
        .await
        .unwrap();
    assert!(types.iter().all(|t| t.forward != "sworn to"), "FR-039");
    let theirs = lore_entry_relationships_impl(&state, player, order)
        .await
        .unwrap();
    assert_eq!(theirs.len(), 1);
    assert!(
        lore_entry_relationships_impl(&state, player, vault)
            .await
            .is_err()
    );
    // A player may not make one the Game Master's alone.
    let refused = add_lore_relationship_impl(
        &state,
        player,
        AddLoreRelationshipInput {
            gm_only: Some(true),
            ..add(hesk, order, "ally_of")
        },
    )
    .await;
    assert!(refused.is_err());

    let gm_graph = world_lore_graph_impl(&state, gm, t.world).await.unwrap();
    assert_eq!(gm_graph.edges.len(), 3);
}

#[tokio::test]
async fn world_types_are_unique_renamed_retired_moved_and_deleted() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let gm = Viewer::caller(t.gm, false);
    let player = Viewer::caller(t.player, false);
    let hesk = entry(&state, &t, "Mother Hesk", false).await;
    let order = entry(&state, &t, "The Order", false).await;

    assert!(
        create_lore_relationship_type_impl(&state, player, t.world, "rivals", None, true)
            .await
            .is_err(),
        "whoever runs the world"
    );
    let clash =
        create_lore_relationship_type_impl(&state, gm, t.world, "Member Of", None, true).await;
    assert!(
        clash
            .unwrap_err()
            .message
            .contains("already a relationship type")
    );
    let rivals = create_lore_relationship_type_impl(&state, gm, t.world, "rivals", None, true)
        .await
        .unwrap();
    let dup = create_lore_relationship_type_impl(&state, gm, t.world, "RIVALS", None, true).await;
    assert!(dup.is_err());
    let rival_id = Uuid::parse_str(&rivals.key).unwrap();

    add_lore_relationship_impl(&state, gm, add(hesk, order, &rivals.key))
        .await
        .unwrap();
    add_lore_relationship_impl(&state, gm, add(hesk, order, "ally_of"))
        .await
        .unwrap();

    let renamed =
        update_lore_relationship_type_impl(&state, gm, rival_id, Some("feuds with"), None, None)
            .await
            .unwrap();
    assert_eq!(renamed.forward, "feuds with");
    let flip =
        update_lore_relationship_type_impl(&state, gm, rival_id, None, Some("x"), Some(false))
            .await;
    assert!(flip.unwrap_err().message.contains("still used by 1"));

    let retired = retire_lore_relationship_type_impl(&state, gm, rival_id, true)
        .await
        .unwrap();
    assert!(retired.retired);
    let wren = entry(&state, &t, "Wren", false).await;
    let blocked = add_lore_relationship_impl(&state, gm, add(wren, order, &rivals.key)).await;
    assert!(blocked.unwrap_err().message.contains("retired"));
    let still = lore_entry_relationships_impl(&state, gm, hesk)
        .await
        .unwrap();
    assert!(
        still.iter().any(|r| r.wording == "feuds with"),
        "kept readable"
    );

    // Moved to "ally of": the pair already has one, so it stays.
    let left = move_lore_relationships_impl(&state, gm, rival_id, "ally_of")
        .await
        .unwrap();
    assert_eq!(left.len(), 1);
    assert!(
        delete_lore_relationship_type_impl(&state, gm, rival_id)
            .await
            .is_err()
    );
    let left = move_lore_relationships_impl(&state, gm, rival_id, "enemy_of")
        .await
        .unwrap();
    assert!(left.is_empty());
    assert!(
        delete_lore_relationship_type_impl(&state, gm, rival_id)
            .await
            .unwrap()
    );
}
