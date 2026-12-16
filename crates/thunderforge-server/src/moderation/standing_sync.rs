//! Spec 109: the Diesel forms of the standing operations other areas still
//! call on a Diesel connection. Bodies unchanged from before the cutover;
//! [`super`] holds the sqlx forms everything in this area uses. Phase 5
//! deletes this file.

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde_json::json;
use uuid::Uuid;

use super::{AppealDecision, Ladder, Refused, appeal_state, closed_reason, is_due_for_deletion};
use crate::models::{AccountTermination, ContentModerationAction, NewContentModerationAction};
use crate::moderation as moderation_root;
use crate::notices;
use crate::schema::{account_terminations, content_moderation_actions};

fn open_termination_of(
    conn: &mut PgConnection,
    account_id: Uuid,
) -> QueryResult<Option<AccountTermination>> {
    account_terminations::table
        .filter(account_terminations::account_id.eq(account_id))
        .filter(account_terminations::closed_at.is_null())
        .select(AccountTermination::as_select())
        .first(conn)
        .optional()
}

/// Is this account disabled right now? The one question every authenticated
/// request asks, so it is one indexed `EXISTS` and nothing more.
pub fn is_disabled_sync(conn: &mut PgConnection, account_id: Uuid) -> QueryResult<bool> {
    diesel::select(diesel::dsl::exists(
        account_terminations::table
            .filter(account_terminations::account_id.eq(account_id))
            .filter(account_terminations::closed_at.is_null())
            .filter(account_terminations::disables_account.eq(true)),
    ))
    .get_result(conn)
}

/// Close a window, and tell the person why when there is still a person.
fn close_termination_sync(
    conn: &mut PgConnection,
    termination: &AccountTermination,
    reason: &str,
    now: DateTime<Utc>,
) -> QueryResult<()> {
    diesel::update(account_terminations::table.filter(account_terminations::id.eq(termination.id)))
        .set((
            account_terminations::closed_at.eq(Some(now)),
            account_terminations::closed_reason.eq(Some(reason)),
        ))
        .execute(conn)?;

    let notice = match reason {
        closed_reason::STRIKES_AGED_OUT
        | closed_reason::COUNTER_NOTICE
        | closed_reason::ADMIN_REVERSED => {
            Some((notices::kind::ACCOUNT_RESTORED, json!({ "reason": reason })))
        }
        closed_reason::APPEAL_UPHELD => {
            Some((notices::kind::APPEAL_RESOLVED, json!({ "upheld": true })))
        }
        // Deleted: there is nobody left to tell.
        _ => None,
    };
    if let Some((kind, payload)) = notice
        && termination.disables_account
    {
        notices::record_sync(conn, termination.account_id, kind, None, Some(payload))?;
    }
    Ok(())
}

/// Carry out a window's end: real deletion (FR-036), then the row closed as
/// the record that it happened. One transaction.
///
/// What survives is stated in `contracts/standing-and-termination.md`: the
/// agreements with the name removed, the moderation cases, and this row —
/// nothing that names the person.
pub fn execute_termination_sync(
    conn: &mut PgConnection,
    termination: &AccountTermination,
    now: DateTime<Utc>,
) -> QueryResult<Vec<String>> {
    conn.transaction(|conn| {
        let summary = crate::users::delete_user_data_on(conn, termination.account_id)?;
        close_termination_sync(conn, termination, closed_reason::DELETED, now)?;
        // Spec 048: the stored sheet files, for the caller to delete once
        // this has committed.
        Ok(summary.sheet_file_keys)
    })
}

/// FR-031: the person appeals. One appeal per window, in their own words.
pub fn file_appeal_sync(
    conn: &mut PgConnection,
    account_id: Uuid,
    statement: &str,
    now: DateTime<Utc>,
) -> Result<AccountTermination, String> {
    let termination = open_termination_of(conn, account_id)
        .map_err(|_| "Failed to read the account's standing".to_string())?
        .ok_or_else(|| "There is no open decision on this account to appeal".to_string())?;
    if termination.appeal_state != appeal_state::NONE {
        return Err("An appeal has already been filed against this decision".to_string());
    }

    diesel::update(account_terminations::table.filter(account_terminations::id.eq(termination.id)))
        .set((
            account_terminations::appeal_state.eq(appeal_state::OPEN),
            account_terminations::appeal_statement.eq(Some(statement)),
            account_terminations::appeal_filed_at.eq(Some(now)),
        ))
        .returning(AccountTermination::as_returning())
        .get_result(conn)
        .map_err(|_| "Failed to file the appeal".to_string())
}

/// Put a case back the way the moderation programme always has: a
/// `content_restored` event, which is what stops a case counting (FR-033).
fn restore_case_sync(conn: &mut PgConnection, case_id: Uuid) -> QueryResult<()> {
    let last: ContentModerationAction = content_moderation_actions::table
        .filter(content_moderation_actions::case_id.eq(case_id))
        .order(content_moderation_actions::created_at.desc())
        .select(ContentModerationAction::as_select())
        .first(conn)?;
    diesel::insert_into(content_moderation_actions::table)
        .values(NewContentModerationAction {
            case_id,
            action_type: moderation_root::action_type::CONTENT_RESTORED.to_string(),
            entity_type: last.entity_type,
            entity_id: last.entity_id,
            world_id: last.world_id,
            account_id: last.account_id,
            claimant_name: String::new(),
            claimant_contact: String::new(),
            copyrighted_work_description: String::new(),
            infringing_material_location: String::new(),
            good_faith_statement: false,
            accuracy_statement: false,
            signature: String::new(),
            validity_result: None,
            missing_elements: None,
            counter_notice_id: None,
            restoration_due_at: None,
            created_by: None,
        })
        .execute(conn)?;
    Ok(())
}

impl From<diesel::result::Error> for Refused {
    fn from(error: diesel::result::Error) -> Self {
        Self(format!("Failed to record the decision: {error}"))
    }
}

/// An administrator decides an appeal.
///
/// **Upheld** (FR-033): the case it overturned is restored, the window closes
/// and the account is restored. **Rejected**: the window resumes from the date
/// already fixed, so filing on day 29 bought no second window (FR-034).
pub fn resolve_appeal_sync(
    conn: &mut PgConnection,
    account_id: Uuid,
    resolved_by: Uuid,
    decision: &AppealDecision,
    ladder: Ladder,
    now: DateTime<Utc>,
) -> Result<AccountTermination, String> {
    let upheld = decision.upheld;
    let note = decision.note.as_deref();
    let overturned_case = decision.overturned_case;
    conn.transaction::<_, Refused, _>(|conn| {
        let termination = open_termination_of(conn, account_id)
            .map_err(|_| "Failed to read the account's standing".to_string())?
            .ok_or_else(|| "There is no open decision on this account".to_string())?;
        if termination.appeal_state != appeal_state::OPEN {
            return Err("There is no open appeal on this account".to_string().into());
        }

        let decided = diesel::update(
            account_terminations::table.filter(account_terminations::id.eq(termination.id)),
        )
        .set((
            account_terminations::appeal_state.eq(if upheld {
                appeal_state::UPHELD
            } else {
                appeal_state::REJECTED
            }),
            account_terminations::appeal_resolved_at.eq(Some(now)),
            account_terminations::appeal_resolved_by.eq(Some(resolved_by)),
            account_terminations::appeal_note.eq(note),
        ))
        .returning(AccountTermination::as_returning())
        .get_result(conn)
        .map_err(|_| "Failed to record the decision".to_string())?;

        if !upheld {
            notices::record_sync(
                conn,
                account_id,
                notices::kind::APPEAL_RESOLVED,
                None,
                Some(json!({
                    "upheld": false,
                    "deletionDueAt": decided.deletion_due_at.to_rfc3339(),
                    "requiresHuman": decided.requires_human,
                })),
            )
            .map_err(|_| "Failed to tell the person".to_string())?;
            return Ok(decided);
        }

        let strikes = moderation_root::strikes_of(conn, account_id, ladder.lookback_days)
            .map_err(|_| "Failed to read the account's strikes".to_string())?;
        let case = match overturned_case {
            Some(case) if strikes.iter().any(|s| s.case_id == case) => case,
            Some(_) => {
                return Err("That case is not one of this account's strikes"
                    .to_string()
                    .into());
            }
            None => {
                strikes
                    .last()
                    .ok_or_else(|| "This account holds no strike to overturn".to_string())?
                    .case_id
            }
        };
        restore_case_sync(conn, case).map_err(|_| "Failed to restore the case".to_string())?;
        close_termination_sync(conn, &decided, closed_reason::APPEAL_UPHELD, now)
            .map_err(|_| "Failed to close the decision".to_string())?;

        // The row as it now stands — closed — rather than as it was a moment
        // ago, so the caller shows the administrator what actually happened.
        Ok(account_terminations::table
            .filter(account_terminations::id.eq(decided.id))
            .select(AccountTermination::as_select())
            .first(conn)?)
    })
    .map_err(|Refused(message)| message)
}

/// An administrator carries out a window that waits for a person.
pub fn execute_by_administrator_sync(
    conn: &mut PgConnection,
    account_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<String>, String> {
    let termination = open_termination_of(conn, account_id)
        .map_err(|_| "Failed to read the account's standing".to_string())?
        .ok_or_else(|| "There is no open decision on this account".to_string())?;
    if !termination.disables_account {
        return Err(
            "This is the instance's last administrator. Deleting it would lock the instance out \
             of its own administration; appoint another administrator first."
                .to_string(),
        );
    }
    if termination.appeal_state == appeal_state::OPEN {
        return Err("An appeal is open; decide it first".to_string());
    }
    if !is_due_for_deletion(&termination, now) {
        return Err("The window has not ended".to_string());
    }
    execute_termination_sync(conn, &termination, now)
        .map_err(|e| format!("Failed to delete the account: {e}"))
}
