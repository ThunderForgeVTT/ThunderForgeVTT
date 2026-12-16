//! What a world says its repository should contain, asserted against a real
//! world rather than a mock.
//!
//! These need a database because the plan is a statement about a world's
//! actual rows — its tree, its tags, its moderation state. What they do *not*
//! need is a remote, a clone, a credential, or a repository host, which is the
//! whole reason planning is a separate module from the pass that applies it.

use uuid::Uuid;

use super::*;
use crate::test_support::pg::{TestDb, insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;

fn insert_entry(
    db: &mut TestDb,
    world_id: Uuid,
    created_by: Uuid,
    title: &str,
    content: &str,
    parent: Option<Uuid>,
) -> Uuid {
    let (title, content) = (title.to_owned(), content.to_owned());
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_lore_entries
                     (id, world_id, title, slug, content, created_by, created_at, updated_at,
                      parent_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8)",
                id,
                world_id,
                title,
                format!("s-{}", id.simple()),
                content,
                created_by,
                now,
                parent,
            )
            .execute(&mut *c)
            .await
            .expect("insert lore entry");
            id
        })
    })
}

fn disable_entry(db: &mut TestDb, world_id: Uuid, entry_id: Uuid) {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO content_moderation_actions
                     (id, case_id, action_type, entity_type, entity_id, world_id,
                      claimant_name, claimant_contact, copyrighted_work_description,
                      infringing_material_location, good_faith_statement,
                      accuracy_statement, signature)
                 VALUES ($1, $2, 'content_disabled', $3, $4, $5, 'A Claimant',
                         'claimant@example.test', 'A work', 'somewhere', true, true,
                         'A Claimant')",
                Uuid::now_v7(),
                Uuid::now_v7(),
                // What a real takedown writes — `ModerationEntityType::WorldLoreEntry
                // .as_db_str()`, the value `submit_takedown_notice` stores and
                // `effective_status` looks up.
                //
                // This helper said "lore_entry" until 2026-09-07, which is what
                // let the whole family of tests below pass against a filter that
                // did nothing: production asked for "lore_entry" too, so the
                // fixture and the defect agreed with each other and the disabled
                // entry was found by neither the filter nor the test.
                crate::graphql::types::ModerationEntityType::WorldLoreEntry.as_db_str(),
                entry_id,
                world_id,
            )
            .execute(&mut *c)
            .await
            .expect("insert moderation action");
        })
    });
}

fn world_with_owner() -> (crate::AppState, Uuid, Uuid) {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    (state, world, owner)
}

/// FR-007 and FR-008: one file per entry, in directories mirroring the tree.
#[tokio::test]
async fn the_tree_becomes_directories_and_one_file_per_entry() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();

    let parent = insert_entry(&mut db, world, owner, "Westeros", "A continent.", None);
    insert_entry(
        &mut db,
        world,
        owner,
        "The Red Keep",
        "A castle.",
        Some(parent),
    );

    let plan = plan_world(&state, world).await.expect("a plan");

    assert_eq!(plan.files.len(), 2, "expected one file per entry");
    let paths: Vec<&str> = plan.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.iter().any(|p| p.contains("westeros")));
    assert!(
        paths.iter().any(|p| p.contains("westeros/")),
        "the child did not land under its parent: {paths:?}",
    );
}

/// FR-015 and SC-009. The interesting half is the second assertion: the rest
/// of the world must still synchronise, so this filters rather than fails.
#[tokio::test]
async fn a_disabled_entry_is_absent_and_does_not_stop_the_others() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();

    let kept = insert_entry(&mut db, world, owner, "Kept Entry", "Fine.", None);
    let disabled = insert_entry(&mut db, world, owner, "Taken Down", "Not fine.", None);
    disable_entry(&mut db, world, disabled);

    let plan = plan_world(&state, world).await.expect("a plan");

    let ids: Vec<Uuid> = plan.files.iter().map(|f| f.entry_id).collect();
    assert!(
        ids.contains(&kept),
        "an unrelated entry stopped synchronising"
    );
    assert!(!ids.contains(&disabled), "a disabled entry was mirrored");
}

/// The ordering that matters. Assigning paths first and filtering afterwards
/// would leave a survivor carrying a disambiguation suffix earned against a
/// sibling that is no longer there — a takedown on one entry renaming another,
/// producing a commit for an entry nobody touched.
#[tokio::test]
async fn disabling_a_colliding_sibling_does_not_rename_the_survivor() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();

    let survivor = insert_entry(&mut db, world, owner, "The Keep", "One.", None);
    let doomed = insert_entry(&mut db, world, owner, "the keep", "Two.", None);

    let before = plan_world(&state, world).await.expect("a plan");
    let survivor_path_before = before
        .files
        .iter()
        .find(|f| f.entry_id == survivor)
        .expect("survivor present")
        .path
        .clone();

    disable_entry(&mut db, world, doomed);

    let after = plan_world(&state, world).await.expect("a plan");
    let survivor_path_after = &after
        .files
        .iter()
        .find(|f| f.entry_id == survivor)
        .expect("survivor still present")
        .path;

    assert_eq!(
        &survivor_path_before, survivor_path_after,
        "a takedown on one entry renamed another",
    );
}

/// Two passes over an unchanged world must produce byte-identical plans, or a
/// pass commits on every run and the history becomes noise.
#[tokio::test]
async fn planning_twice_produces_the_same_thing() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();
    insert_entry(&mut db, world, owner, "Stable", "Unchanged.", None);
    insert_entry(&mut db, world, owner, "Also Stable", "Unchanged too.", None);

    let first = plan_world(&state, world).await.expect("a plan");
    let second = plan_world(&state, world).await.expect("a plan");

    let render = |p: &Plan| {
        p.files
            .iter()
            .map(|f| format!("{}\n{}", f.path, f.contents))
            .collect::<Vec<_>>()
            .join("\n---\n")
    };
    assert_eq!(render(&first), render(&second));
}

/// FR-011: the body is the entry's markdown as authored. A plan that
/// reformatted would fail SC-008's round trip, but it would fail it far from
/// here — this catches it at the source.
#[tokio::test]
async fn the_body_is_not_reformatted() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();
    let awkward = "Heading\n=======\n\n*  ragged bullet\n+   another\n\n\n\ntrailing   ";
    insert_entry(&mut db, world, owner, "Awkward", awkward, None);

    let plan = plan_world(&state, world).await.expect("a plan");
    let file = &plan.files[0];

    assert!(
        file.contents.ends_with(awkward),
        "the body was altered on the way out",
    );
}

/// FR-014: the uploaded original only. A derived rendition in the repository
/// would multiply an image-heavy world's clone for nothing a reader notices.
#[tokio::test]
async fn only_the_uploaded_original_is_planned_for_an_image() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();
    let entry = insert_entry(&mut db, world, owner, "Illustrated", "See below.", None);

    let asset = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_image_assets (id, lore_entry_id, uploaded_by, content_type, byte_size)
         VALUES ($1, $2, $3, 'image/webp', 1024)",
        asset,
        entry,
        owner,
    )
    .execute(&state.pg)
    .await
    .expect("insert image asset");

    let plan = plan_world(&state, world).await.expect("a plan");

    assert_eq!(plan.images.len(), 1);
    assert_eq!(plan.images[0].path, format!("{IMAGE_DIR}/{asset}.webp"));
    assert!(
        !plan.images[0].object_key.contains("thumb"),
        "a derived rendition was planned",
    );
}

/// FR-013: a link the app resolves to something that is not lore stays
/// readable and is recorded. Silently dropping it, or turning it into a
/// broken lore link, are the two failures this rules out.
///
/// The actor has to actually exist. An earlier version of this test wrote the
/// link without creating one and asserted a note anyway — and the code was
/// right to refuse it, for the reason the next test states.
#[tokio::test]
async fn a_non_lore_link_is_recorded_rather_than_dropped() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();

    let scene = crate::test_support::pg::insert_test_scene(&mut db, world, owner);
    let actor = crate::test_support::pg::insert_test_actor(&mut db, world, scene, owner);
    sqlx::query!(
        "UPDATE world_actors SET label = 'Ser Willem' WHERE id = $1",
        actor
    )
    .execute(&state.pg)
    .await
    .expect("name the actor");

    insert_entry(
        &mut db,
        world,
        owner,
        "Court",
        "Attended by [[Ser Willem]].",
        None,
    );

    let plan = plan_world(&state, world).await.expect("a plan");

    assert!(
        plan.files[0].contents.contains("Ser Willem"),
        "the link text was dropped from the body",
    );
    assert!(
        plan.notes
            .iter()
            .any(|n| n.kind == "unresolvable_cross_link"),
        "no fidelity note recorded the loss",
    );
}

/// The other side of FR-013, and the reason the test above needs a real actor.
///
/// A `[[link]]` that resolves to nothing in the app has lost no fidelity by
/// being mirrored — it was already going nowhere. Recording a note for it
/// would assert a loss that did not occur, and would fill a Game Master's
/// fidelity list with their own typos, which is how a list meant to be read
/// stops being read.
#[tokio::test]
async fn a_link_that_resolves_to_nothing_is_not_reported_as_a_loss() {
    let (state, world, owner) = world_with_owner();
    let mut db = test_db();
    insert_entry(
        &mut db,
        world,
        owner,
        "Court",
        "Attended by [[Nobody At All]].",
        None,
    );

    let plan = plan_world(&state, world).await.expect("a plan");

    assert!(
        plan.files[0].contents.contains("Nobody At All"),
        "a broken link was altered rather than left alone",
    );
    assert!(
        !plan
            .notes
            .iter()
            .any(|n| n.kind == "unresolvable_cross_link"),
        "a link that went nowhere was reported as a fidelity loss",
    );
}
