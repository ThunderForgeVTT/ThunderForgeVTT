//! Spec 113 US2 (T026): link the whole world.

use super::*;
use crate::graphql::lore_autolink::set_lore_auto_link_impl;
use crate::graphql::mutations_lore::{
    CreateLoreEntryInput, UpdateLoreEntryInput, create_lore_entry_impl, update_lore_entry_impl,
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

async fn entry(state: &AppState, t: &Table, title: &str, content: &str, hidden: bool) -> LoreEntry {
    create_lore_entry_impl(
        state,
        t.gm,
        false,
        CreateLoreEntryInput {
            world_id: t.world,
            title: title.into(),
            content: Some(content.into()),
            hidden: Some(hidden),
        },
    )
    .await
    .expect("create")
}

fn decide(group: &LoreLinkProposalGroup, accept: &[Uuid], reject: &[Uuid]) -> LoreProposalDecision {
    LoreProposalDecision {
        source_entry_id: group.source_entry.id,
        expected_revision_id: group.expected_revision_id,
        accept_target_ids: accept.to_vec(),
        reject_target_ids: reject.to_vec(),
    }
}

async fn lore_events(state: &AppState, world: Uuid) -> i64 {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM world_events WHERE world_id = $1 AND event_code = 46"#,
        world
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn proposals_are_grouped_accepted_once_and_rejected_for_good() {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    let t = table();
    let gm = Viewer::caller(t.gm, false);
    // Written with linking off, so the world starts unlinked.
    set_lore_auto_link_impl(&state, gm, t.world, false)
        .await
        .unwrap();
    let hesk = entry(&state, &t, "Mother Hesk", "", false).await;
    let order = entry(&state, &t, "The Order", "", false).await;
    let vault = entry(&state, &t, "The Sealed Vault", "", true).await;
    let door = entry(
        &state,
        &t,
        "The Cellar Door",
        "Mother Hesk guards it. The Order wants it. Mother Hesk again. The Sealed Vault.",
        false,
    )
    .await;
    let inn = entry(&state, &t, "The Inn", "The Order drinks here.", false).await;

    assert!(
        lore_link_proposals_impl(&state, Viewer::caller(t.player, false), t.world)
            .await
            .is_err(),
        "players are refused"
    );
    let groups = lore_link_proposals_impl(&state, gm, t.world).await.unwrap();
    assert_eq!(groups.len(), 2, "{groups:?}");
    let door_group = groups
        .iter()
        .find(|g| g.source_entry.id == door.id)
        .unwrap();
    let targets: Vec<Uuid> = door_group.proposals.iter().map(|p| p.target.id).collect();
    assert_eq!(targets.len(), 2, "first mention only, never hidden");
    assert!(!targets.contains(&vault.id));
    assert!(
        door_group
            .proposals
            .iter()
            .any(|p| p.sentence.contains("guards"))
    );

    let before = lore_events(&state, t.world).await;
    let (results, changed) = apply_lore_link_proposals_impl(
        &state,
        gm,
        t.world,
        vec![decide(door_group, &[hesk.id], &[order.id])],
    )
    .await
    .unwrap();
    assert_eq!(results[0].outcome, LoreProposalOutcome::Linked);
    assert_eq!(results[0].linked, 1);
    assert_eq!(changed, vec![door.id]);
    assert_eq!(
        lore_events(&state, t.world).await,
        before + 1,
        "one event per changed entry"
    );

    let groups = lore_link_proposals_impl(&state, gm, t.world).await.unwrap();
    assert!(
        groups.iter().all(|g| g.source_entry.id != door.id),
        "the accepted one is linked, the rejected one gone: {groups:?}"
    );
    let inn_group = groups.iter().find(|g| g.source_entry.id == inn.id).unwrap();

    // Saved between preview and accept: left alone, rejections still kept.
    update_lore_entry_impl(
        &state,
        t.gm,
        false,
        UpdateLoreEntryInput {
            lore_entry_id: inn.id,
            title: None,
            content: Some("The Order drinks here, and Mother Hesk.".into()),
            expected_current_revision_id: inn.current_revision_id,
        },
    )
    .await
    .unwrap();
    let (results, changed) = apply_lore_link_proposals_impl(
        &state,
        gm,
        t.world,
        vec![decide(inn_group, &[order.id], &[hesk.id])],
    )
    .await
    .unwrap();
    assert_eq!(results[0].outcome, LoreProposalOutcome::ChangedSince);
    assert!(changed.is_empty());
    let groups = lore_link_proposals_impl(&state, gm, t.world).await.unwrap();
    let inn_group = groups.iter().find(|g| g.source_entry.id == inn.id).unwrap();
    let left: Vec<Uuid> = inn_group.proposals.iter().map(|p| p.target.id).collect();
    assert_eq!(left, vec![order.id], "the rejection stuck");
}

#[tokio::test]
async fn an_editor_who_does_not_run_the_world_is_refused() {
    let state = test_app_state();
    let t = table();
    entry(&state, &t, "Mother Hesk", "", false).await;
    let refused = apply_lore_link_proposals_impl(
        &state,
        Viewer::caller(t.player, false),
        t.world,
        Vec::new(),
    )
    .await;
    assert!(refused.is_err());
}
