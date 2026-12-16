//! T017: the two constraints spec 034 leans on, exercised rather than assumed.
//!
//! FR-001 ("a world MUST have at most one connection") and FR-033 ("two worlds
//! MUST NOT synchronise into the same directory of the same repository") are
//! both enforced in the schema rather than in application code, because
//! enforcing them in application code would be enforcing them nowhere — every
//! future insert path would have to remember, and one of them eventually will
//! not.
//!
//! That argument is only worth anything if the constraints actually reject. A
//! `UNIQUE` written into a migration that never ran, or that was quietly
//! dropped by a later one, looks identical in the source to one that works.
//! These two tests are the difference between the rule being enforced and the
//! rule being commented.

use uuid::Uuid;

use crate::models::LoreRepositoryConnection;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};

/// Insert a connection row as it stands, for the lore sync tests. Spec 109:
/// what `diesel::insert_into(..).values(row)` did, through sqlx.
pub(crate) async fn insert_connection(
    conn: &mut sqlx::PgConnection,
    row: &LoreRepositoryConnection,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO lore_repository_connections (
             id, world_id, host_kind, installation_ref, repository_ref, branch, directory,
             incoming_enabled, notice_acknowledged_at, state, state_reason,
             repository_is_public, visibility_checked_at, deactivated_at, deactivated_reason,
             last_synced_at, last_written_commit, created_by, updated_by, created_at,
             updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                 $18, $19, $20, $21)",
        row.id,
        row.world_id,
        row.host_kind,
        row.installation_ref,
        row.repository_ref,
        row.branch,
        row.directory,
        row.incoming_enabled,
        row.notice_acknowledged_at,
        row.state,
        row.state_reason,
        row.repository_is_public,
        row.visibility_checked_at,
        row.deactivated_at,
        row.deactivated_reason,
        row.last_synced_at,
        row.last_written_commit,
        row.created_by,
        row.updated_by,
        row.created_at,
        row.updated_at,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

fn connection_row(world_id: Uuid, owner: Uuid, repo: &str, dir: &str) -> LoreRepositoryConnection {
    let now = chrono::Utc::now().naive_utc();
    LoreRepositoryConnection {
        id: Uuid::now_v7(),
        world_id,
        host_kind: "test".to_string(),
        installation_ref: "test-installation".to_string(),
        repository_ref: repo.to_string(),
        branch: "main".to_string(),
        directory: dir.to_string(),
        incoming_enabled: false,
        notice_acknowledged_at: None,
        state: "never_configured".to_string(),
        state_reason: None,
        repository_is_public: None,
        visibility_checked_at: None,
        deactivated_at: None,
        deactivated_reason: None,
        last_synced_at: None,
        last_written_commit: None,
        created_by: owner,
        updated_by: owner,
        created_at: now,
        updated_at: now,
    }
}

/// FR-001. A second connection for one world is refused by the database, not
/// by whichever code path happened to check first.
#[tokio::test]
async fn a_world_cannot_have_two_connections() {
    let mut db = test_db();
    let state = crate::test_support::test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let repo = format!("owner/{}", Uuid::now_v7());

    insert_connection(&mut conn, &connection_row(world, owner, &repo, "lore"))
        .await
        .expect("the first connection is accepted");

    let second = insert_connection(
        &mut conn,
        &connection_row(world, owner, &repo, "somewhere-else"),
    )
    .await;

    assert!(
        second.is_err(),
        "a world accepted a second connection — FR-001 is not enforced",
    );
}

/// FR-033. Two worlds writing into one directory of one repository would
/// interleave two histories into one tree, and neither owner would be able to
/// tell which commits were theirs.
#[tokio::test]
async fn two_worlds_cannot_claim_one_directory() {
    let mut db = test_db();
    let state = crate::test_support::test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    let owner = insert_test_user(&mut db);
    let first_world = insert_test_world(&mut db, owner);
    let second_world = insert_test_world(&mut db, owner);
    let repo = format!("owner/{}", Uuid::now_v7());

    insert_connection(
        &mut conn,
        &connection_row(first_world, owner, &repo, "lore"),
    )
    .await
    .expect("the first world claims the directory");

    let clash = insert_connection(
        &mut conn,
        &connection_row(second_world, owner, &repo, "lore"),
    )
    .await;

    assert!(
        clash.is_err(),
        "two worlds claimed one repository directory — FR-033 is not enforced",
    );

    // The same repository with a *different* directory is allowed, which is
    // the other half of FR-033 and the half a too-broad constraint would break:
    // a user with several worlds may keep them in one repository.
    insert_connection(
        &mut conn,
        &connection_row(second_world, owner, &repo, "other-lore"),
    )
    .await
    .expect("a second world may use a different directory of the same repository");
}

/// The state column's CHECK. A typo'd state would otherwise persist and then
/// fail to match anywhere it is read, which surfaces far from its cause.
#[tokio::test]
async fn an_unknown_connection_state_is_refused() {
    let mut db = test_db();
    let state = crate::test_support::test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");

    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let mut row = connection_row(world, owner, &format!("owner/{}", Uuid::now_v7()), "lore");
    row.state = "definitely-not-a-state".to_string();

    assert!(
        insert_connection(&mut conn, &row).await.is_err(),
        "an unknown state was accepted",
    );
}
