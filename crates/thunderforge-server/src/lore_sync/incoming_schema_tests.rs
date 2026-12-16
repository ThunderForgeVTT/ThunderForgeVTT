//! Spec 034 US3: the schema's own guarantees for incoming proposals,
//! exercised rather than assumed. Apart from `incoming_tests.rs` for length.

use super::tests::fixture;
use super::*;
use crate::test_support::pg::insert_test_lore_entry;

// ---------------------------------------------------------------------
// The schema's own guarantees
// ---------------------------------------------------------------------

/// FR-023 in the database. A row claiming to have written a revision
/// without being accepted would mean lore had changed with nobody agreeing
/// to it — the one thing this story must not allow — so the constraint is
/// exercised rather than assumed.
#[tokio::test]
async fn an_applied_revision_cannot_be_recorded_without_an_acceptance() {
    let mut f = fixture(true).await;
    let entry_id = insert_test_lore_entry(&mut f.db, f.world, f.user);
    let revision_id = write_revision(
        &mut f.conn,
        entry_id,
        "Text.",
        f.user,
        Utc::now().naive_utc(),
    )
    .await
    .expect("a revision");

    let mut row = row_for(
        &f.gate,
        &DetectedChange::Update {
            lore_entry_id: entry_id,
            repository_path: "lore/entry.md".to_string(),
            incoming_body: "Text.".to_string(),
            base_revision_id: None,
            app_revision_id: None,
            also_changed_in_app: false,
        },
        Utc::now().naive_utc(),
    );
    row.applied_revision_id = Some(revision_id);

    assert!(
        insert_row(&mut f.conn, &row).await.is_err(),
        "a pending row claimed to have applied a revision",
    );
}

/// A decision with no decider and no time is not a decision. Without this
/// constraint "accepted by nobody" is representable and the audit trail
/// FR-023 rests on has a hole in it.
#[tokio::test]
async fn a_decision_without_a_decider_is_refused() {
    let mut f = fixture(true).await;
    let entry_id = insert_test_lore_entry(&mut f.db, f.world, f.user);
    let mut row = row_for(
        &f.gate,
        &DetectedChange::Update {
            lore_entry_id: entry_id,
            repository_path: "lore/entry.md".to_string(),
            incoming_body: "Text.".to_string(),
            base_revision_id: None,
            app_revision_id: None,
            also_changed_in_app: false,
        },
        Utc::now().naive_utc(),
    );
    row.status = STATUS_ACCEPTED.to_string();

    assert!(
        insert_row(&mut f.conn, &row).await.is_err(),
        "a change was accepted by nobody at no time",
    );
}

/// FR-027 in the database. A proposal for a new entry that also names an
/// existing one is the exact shape of the mistake FR-027 forbids, and it is
/// refused by the schema rather than by whichever code path remembered.
#[tokio::test]
async fn a_new_entry_proposal_cannot_name_an_existing_entry() {
    let mut f = fixture(true).await;
    let entry_id = insert_test_lore_entry(&mut f.db, f.world, f.user);
    let mut row = row_for(
        &f.gate,
        &DetectedChange::NewEntry {
            repository_path: "westeros/the-salt-road.md".to_string(),
            proposed_title: "The Salt Road".to_string(),
            incoming_body: "It runs east.".to_string(),
        },
        Utc::now().naive_utc(),
    );
    row.lore_entry_id = Some(entry_id);

    assert!(
        insert_row(&mut f.conn, &row).await.is_err(),
        "a file was allowed to be a new entry and an existing entry at once",
    );
}
