//! Tests for `queries/lore.rs` (spec 012), apart for length.

use super::*;
use crate::compendium::origin::ContentOrigin;
use crate::test_support::pg::{
    TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;

fn insert_lore_entry(
    db: &mut TestDb,
    world_id: Uuid,
    created_by: Uuid,
    title: &str,
    slug: &str,
) -> Uuid {
    let (title, slug) = (title.to_owned(), slug.to_owned());
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_lore_entries
                     (id, world_id, title, slug, content, created_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, '', $5, $6, $6)",
                id,
                world_id,
                title,
                slug,
                created_by,
                now,
            )
            .execute(c)
            .await
            .expect("failed to insert test lore entry");
            id
        })
    })
}

/// FR-001: any world member sees the full roster, unfiltered by
/// per-entry permission.
#[tokio::test]
async fn world_lore_entries_returns_all_entries_for_a_member() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    insert_lore_entry(&mut conn, world_id, owner_id, "Entry A", "entry-a");
    insert_lore_entry(&mut conn, world_id, owner_id, "Entry B", "entry-b");

    let entries = world_lore_entries_impl(&state, owner_id, false, world_id)
        .await
        .expect("owner should list entries");
    assert_eq!(entries.len(), 2);
}

/// FR-015: a non-member is denied entirely.
#[tokio::test]
async fn world_lore_entries_rejects_non_member() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let outsider_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let result = world_lore_entries_impl(&state, outsider_id, false, world_id).await;
    assert!(
        result.is_err(),
        "a non-member must not see the world's lore entries"
    );
}

/// FR-014: `lore_entry` returns `None` (not an error) for a
/// nonexistent slug.
#[tokio::test]
async fn lore_entry_returns_none_for_missing_slug() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let entry = lore_entry_impl(&state, owner_id, false, world_id, "does-not-exist")
        .await
        .expect("lookup should not error for a missing slug");
    assert!(entry.is_none());
}

/// FR-007a: `lore_link_targets` returns both a lore entry and an
/// actor of the same title as distinct candidates.
#[tokio::test]
async fn lore_link_targets_disambiguates_same_title_across_kinds() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
    insert_lore_entry(&mut conn, world_id, owner_id, "Ambiguous", "ambiguous");
    conn.run(move |c| {
        Box::pin(async move {
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type,
                     game_system_id, label, created_by, owned_by, is_public, is_npc,
                     created_at, updated_at)
                 VALUES ($1, $2, $3, $4, 'npc', 'generic', 'Ambiguous', $5, $5, false, true,
                         $6, $6)",
                ContentOrigin::Authored as ContentOrigin,
                Uuid::now_v7(),
                world_id,
                scene_id,
                owner_id,
                now,
            )
            .execute(c)
            .await
            .unwrap();
        })
    });

    let targets = lore_link_targets_impl(&state, owner_id, false, world_id, "Ambig")
        .await
        .expect("search should succeed");
    assert_eq!(targets.len(), 2);
    assert!(
        targets
            .iter()
            .any(|t| t.kind == GraphQLLoreLinkTargetKind::LoreEntry)
    );
    assert!(
        targets
            .iter()
            .any(|t| t.kind == GraphQLLoreLinkTargetKind::Actor)
    );
}

/// FR-017: revision history is Viewer-or-above gated and newest first.
#[tokio::test]
async fn lore_entry_revisions_requires_at_least_viewer() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let entry_id = insert_lore_entry(&mut conn, world_id, owner_id, "Entry A", "entry-a");
    let outsider_id = insert_test_user(&mut conn);

    let denied = lore_entry_revisions_impl(&state, outsider_id, false, entry_id).await;
    assert!(denied.is_err(), "a non-member/non-viewer must be denied");

    let player_id = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");

    let allowed = lore_entry_revisions_impl(&state, player_id, false, entry_id).await;
    assert!(
        allowed.is_ok(),
        "a default-Viewer world member should be able to view history"
    );
}

/// FR-030: an ability appears as its own disambiguated autocomplete
/// candidate, and FR-024b keeps GM-only names out of a non-DM's popover.
#[tokio::test]
async fn lore_link_targets_includes_abilities_and_hides_gm_only_from_players() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let player_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");

    for (name, gm_only) in [("Zephyr Bolt", false), ("Zephyr Secret", true)] {
        conn.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_abilities
                         (origin, world_id, name, classification, gm_only, created_by,
                          updated_by)
                     VALUES ($1, $2, $3, 'spell', $4, $5, $5)",
                    ContentOrigin::Authored as ContentOrigin,
                    world_id,
                    name,
                    gm_only,
                    owner_id,
                )
                .execute(c)
                .await
                .expect("insert ability");
            })
        });
    }

    let dm_hits = lore_link_targets_impl(&state, owner_id, false, world_id, "Zephyr")
        .await
        .unwrap();
    let dm_titles: Vec<&str> = dm_hits.iter().map(|t| t.title.as_str()).collect();
    assert!(dm_titles.contains(&"Zephyr Bolt"));
    assert!(
        dm_titles.contains(&"Zephyr Secret"),
        "the DM sees their hidden ability"
    );
    assert!(
        dm_hits
            .iter()
            .any(|t| matches!(t.kind, GraphQLLoreLinkTargetKind::Ability))
    );

    let player_hits = lore_link_targets_impl(&state, player_id, false, world_id, "Zephyr")
        .await
        .unwrap();
    let player_titles: Vec<&str> = player_hits.iter().map(|t| t.title.as_str()).collect();
    assert!(player_titles.contains(&"Zephyr Bolt"));
    assert!(
        !player_titles.contains(&"Zephyr Secret"),
        "a GM-only ability name must not leak through the autocomplete"
    );
}
