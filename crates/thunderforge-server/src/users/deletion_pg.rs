//! Deleting an account's data, on a connection the caller holds — so the
//! termination sweep (spec 039 US7) runs the same code a person deleting
//! their own account does, inside the transaction that closes the window.

use sqlx::{Connection as _, PgConnection};

use super::{UserDataDeleteSummary, shape_cleanup};

/// The deletion itself, on a connection the caller holds, in one
/// transaction.
pub(crate) async fn delete_user_data_on_pg(
    conn: &mut PgConnection,
    user_id: uuid::Uuid,
) -> Result<UserDataDeleteSummary, sqlx::Error> {
    let mut tx = conn.begin().await?;
    // Spec 127 US2: an account with many worlds takes a while to delete,
    // longer than a request's statement budget.
    crate::db::session_budgets::long_job(&mut tx).await?;
    let mut summary = UserDataDeleteSummary::default();

    let owned_world_ids =
        sqlx::query_scalar!("SELECT id FROM worlds WHERE created_by = $1", user_id)
            .fetch_all(&mut *tx)
            .await?;

    // Decided 2026-09-08 (spec 039's contract records it): the account's
    // worlds go, including ones other people play in — but every character
    // owned by somebody else is moved to its player first. In this
    // transaction, so a rescue that failed means nothing was deleted.
    crate::collections::rescue::rescue_characters(&mut tx, user_id, &owned_world_ids).await?;

    if !owned_world_ids.is_empty() {
        summary.world_events_deleted += sqlx::query!(
            "DELETE FROM world_events WHERE world_id = ANY($1)",
            &owned_world_ids,
        )
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;

        summary.worlds_deleted +=
            sqlx::query!("DELETE FROM worlds WHERE id = ANY($1)", &owned_world_ids)
                .execute(&mut *tx)
                .await?
                .rows_affected() as i64;
    }

    // Spec 082 R9: their drawings in worlds that remain, before the user row
    // goes, or its foreign keys refuse the deletion.
    summary.shapes_deleted += shape_cleanup::forget_shapes_of_pg(&mut tx, user_id).await?;

    // Their images on boards of worlds that remain (pasted, imported or a
    // used generated picture). `owner_user_id`, `created_by` and
    // `updated_by` reference the user with no `ON DELETE`, so before this an
    // account that had put one on somebody else's world could not be
    // deleted. Unlike a drawing, an image can be a scene's or a level's
    // background, so it is the world's content: it stays, held by the
    // world's owner, as an edited shape goes back to its creator. Their own
    // worlds' images went with the worlds above.
    sqlx::query!(
        "UPDATE canvas_image_assets AS a
         SET owner_user_id = CASE WHEN a.owner_user_id = $1 THEN w.created_by
                                  ELSE a.owner_user_id END,
             created_by = CASE WHEN a.created_by = $1 THEN w.created_by
                               ELSE a.created_by END,
             updated_by = CASE WHEN a.updated_by = $1 THEN w.created_by
                               ELSE a.updated_by END
         FROM worlds AS w
         WHERE w.id = a.world_id
           AND $1 IN (a.owner_user_id, a.created_by, a.updated_by)",
        user_id
    )
    .execute(&mut *tx)
    .await?;

    // Spec 048 T085: the sheets the account brought go with it; the files
    // are deleted by the caller once this commits.
    let sheets = crate::sheet_import::account::forget_sheets_of(&mut tx, user_id).await?;
    summary.brought_characters_deleted += sheets.characters;
    summary.sheet_file_keys = sheets.keys;

    summary.world_events_deleted +=
        sqlx::query!("DELETE FROM world_events WHERE created_by = $1", user_id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;

    summary.oauth_link_challenges_deleted += sqlx::query!(
        "DELETE FROM oauth_link_challenges WHERE user_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected() as i64;

    summary.login_challenges_deleted += sqlx::query!(
        "DELETE FROM login_two_factor_challenges WHERE user_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected() as i64;

    summary.oauth_links_deleted += sqlx::query!(
        "DELETE FROM user_oauth_accounts WHERE user_id = $1",
        user_id,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected() as i64;

    summary.sessions_deleted +=
        sqlx::query!("DELETE FROM user_sessions WHERE user_id = $1", user_id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;

    // Spec 039 FR-010/FR-037: the agreements survive the account, with the
    // name removed, in this transaction so the redaction and the deletion
    // are one act.
    crate::attestation::redact_for_deleted_account_pg(&mut tx, user_id).await?;

    // Spec 039 FR-037: a notice is addressed to a person and says nothing
    // once they are gone, so unlike an agreement it does not survive them.
    sqlx::query!("DELETE FROM account_notices WHERE account_id = $1", user_id)
        .execute(&mut *tx)
        .await?;

    // Spec 112: pictures still in the making stop, and unused ones expire
    // now (the sweep deletes their objects). Used ones keep their records,
    // naming the person by name (FR-019).
    sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'cancelled', reason_code = 'cancelled',
             reason_message = 'The account was deleted.', counts_against_limit = false,
             finished_at = now(), updated_at = now()
         WHERE requested_by = $1 AND state IN ('waiting', 'running')",
        user_id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE image_generation_jobs SET candidate_expires_at = now(), updated_at = now()
         WHERE requested_by = $1 AND state = 'finished'",
        user_id
    )
    .execute(&mut *tx)
    .await?;

    // Spec 125 (research D5): the shares of the person's generators end
    // with them (their keys go with the account), so requests queued on
    // them end as "sharing stopped". Ended here rather than left to the
    // key's trigger: the account's cascade clears the sharer before that
    // trigger runs, and a live share without its sharer is refused.
    sqlx::query!(
        r#"SELECT end_connection_share(id, 'connection_revoked') AS "ended"
           FROM connection_shares WHERE sharer_id = $1 AND ended_at IS NULL"#,
        user_id
    )
    .fetch_all(&mut *tx)
    .await?;

    summary.users_deleted += sqlx::query!("DELETE FROM users WHERE id = $1", user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;

    tx.commit().await?;
    Ok(summary)
}
