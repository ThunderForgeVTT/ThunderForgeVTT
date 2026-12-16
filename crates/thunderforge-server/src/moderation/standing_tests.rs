//! The ladder, rung by rung, and the two ways a strike stops counting.

use super::*;
use crate::moderation::action_type;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;

/// The shipped defaults, stated rather than read from the environment.
const LADDER: Ladder = Ladder {
    warn_at: 1,
    suspend_publishing_at: 2,
    threshold: 3,
    lookback_days: 365,
    window_days: 30,
    requires_human: true,
};

fn a_strike() -> Strike {
    Strike {
        case_id: Uuid::now_v7(),
        entity_type: "world_item".to_string(),
        entity_id: Uuid::now_v7(),
        world_id: Uuid::now_v7(),
        recorded_at: Utc::now(),
    }
}

/// T055: 0, 1, 2 and 3 strikes. Warned at one, unable to publish at two, and
/// still unable at three — the ladder has no rung where publishing comes back
/// by getting worse.
#[test]
fn the_ladder_at_each_rung() {
    for (count, warned, may_publish) in [
        (0, false, true),
        (1, true, true),
        (2, true, false),
        (3, true, false),
    ] {
        let standing = Standing::from_strikes(LADDER, (0..count).map(|_| a_strike()).collect());
        assert_eq!(standing.strike_count(), count);
        assert_eq!(standing.warned(), warned, "warned at {count} strikes");
        assert_eq!(
            standing.may_publish, may_publish,
            "may publish at {count} strikes"
        );
        assert!(
            !standing.disabled,
            "nothing is disabled until US7 can open a termination"
        );
    }
}

/// An operator who sets the suspension rung above the threshold has not
/// thereby let an account at the threshold publish.
#[test]
fn a_suspension_rung_above_the_threshold_does_not_reopen_publishing() {
    let ladder = Ladder {
        suspend_publishing_at: 5,
        ..LADDER
    };
    let standing = Standing::from_strikes(ladder, (0..3).map(|_| a_strike()).collect());
    assert!(!standing.may_publish);
}

/// One case against `account`, upheld: a notice received and the content
/// disabled — what a valid takedown writes.
async fn an_upheld_case(conn: &mut PgConnection, account: Uuid, world: Uuid) -> Uuid {
    let case_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO content_moderation_actions
             (case_id, action_type, entity_type, entity_id, world_id, account_id,
              claimant_name, claimant_contact, copyrighted_work_description,
              infringing_material_location, good_faith_statement, accuracy_statement,
              signature, validity_result, missing_elements, counter_notice_id,
              restoration_due_at, created_by)
         VALUES ($1, $2, 'world_item', $3, $4, $5, 'Jane Claimant', 'jane@realdomain.org',
                 'An original work.', 'An item.', true, true, 'Jane Claimant', 'valid',
                 NULL, NULL, NULL, NULL)",
        case_id,
        action_type::CONTENT_DISABLED,
        Uuid::now_v7(),
        world,
        account,
    )
    .execute(conn)
    .await
    .expect("case");
    case_id
}

fn an_account_in_a_world() -> (Uuid, Uuid) {
    let mut db = test_db();
    let account = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, account);
    (account, world)
}

async fn notices_for(
    conn: &mut PgConnection,
    account: Uuid,
) -> Vec<(String, Option<serde_json::Value>)> {
    sqlx::query!(
        "SELECT kind, payload FROM account_notices
         WHERE account_id = $1
         ORDER BY created_at ASC",
        account,
    )
    .fetch_all(conn)
    .await
    .expect("notices")
    .into_iter()
    .map(|row| (row.kind, row.payload))
    .collect()
}

async fn moderation_rows_of(conn: &mut PgConnection, account: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM content_moderation_actions WHERE account_id = $1"#,
        account,
    )
    .fetch_one(conn)
    .await
    .expect("count")
}

async fn age_case(conn: &mut PgConnection, case_id: Uuid) {
    sqlx::query!(
        "UPDATE content_moderation_actions SET created_at = $2 WHERE case_id = $1",
        case_id,
        Utc::now() - chrono::Duration::days(400),
    )
    .execute(conn)
    .await
    .expect("age it");
}

async fn closed_reason_of(conn: &mut PgConnection, termination: Uuid) -> Option<String> {
    sqlx::query_scalar!(
        "SELECT closed_reason FROM account_terminations WHERE id = $1",
        termination,
    )
    .fetch_one(conn)
    .await
    .expect("the row outlives the account")
}

/// T055 / FR-035: a strike that ages past the lookback stops counting because
/// the calendar moved — and **nothing else happens**. No notice, no row
/// changed, nobody asked.
#[tokio::test]
async fn a_strike_ageing_past_the_lookback_restores_publishing_and_nothing_else() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, world) = an_account_in_a_world();
    an_upheld_case(&mut conn, account, world).await;
    let ageing = an_upheld_case(&mut conn, account, world).await;

    let suspended = standing_of_pg(&mut conn, account, LADDER)
        .await
        .expect("standing");
    assert_eq!(suspended.strike_count(), 2);
    assert!(!suspended.may_publish);

    // A year and a bit ago. The only thing this test changes is when the
    // case happened, which is what the passage of time changes.
    age_case(&mut conn, ageing).await;
    let rows_before = moderation_rows_of(&mut conn, account).await;

    let restored = standing_of_pg(&mut conn, account, LADDER)
        .await
        .expect("standing");
    assert_eq!(restored.strike_count(), 1);
    assert!(
        restored.may_publish,
        "publishing comes back on its own (FR-035)"
    );

    let rows_after = moderation_rows_of(&mut conn, account).await;
    assert_eq!(rows_before, rows_after, "reading a standing writes nothing");
    assert!(
        notices_for(&mut conn, account).await.is_empty(),
        "and tells nobody anything — an ageing strike is not an event",
    );
}

/// FR-020 / FR-027: restoration follows the existing process. A case resolved
/// in the person's favour stops counting, with no edit to any count.
#[tokio::test]
async fn a_restored_case_stops_counting() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, world) = an_account_in_a_world();
    an_upheld_case(&mut conn, account, world).await;
    let restored = an_upheld_case(&mut conn, account, world).await;
    assert!(
        !standing_of_pg(&mut conn, account, LADDER)
            .await
            .expect("standing")
            .may_publish
    );

    sqlx::query!(
        "INSERT INTO content_moderation_actions
             (case_id, action_type, entity_type, entity_id, world_id, account_id,
              claimant_name, claimant_contact, copyrighted_work_description,
              infringing_material_location, good_faith_statement, accuracy_statement,
              signature, validity_result, missing_elements, counter_notice_id,
              restoration_due_at, created_by)
         VALUES ($1, $2, 'world_item', $3, $4, $5, '', '', '', '', false, false, '',
                 NULL, NULL, NULL, NULL, NULL)",
        restored,
        action_type::CONTENT_RESTORED,
        Uuid::now_v7(),
        world,
        account,
    )
    .execute(&mut *conn)
    .await
    .expect("restore");

    let after = standing_of_pg(&mut conn, account, LADDER)
        .await
        .expect("standing");
    assert_eq!(after.strike_count(), 1);
    assert!(after.may_publish);
}

/// FR-028: each strike is told — what it was, that it counts, how many remain,
/// when it stops counting — and the one that reaches the suspension rung says
/// so as well.
#[tokio::test]
async fn each_strike_is_told_and_the_suspending_one_says_so() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, world) = an_account_in_a_world();

    let first = an_upheld_case(&mut conn, account, world).await;
    tell_of_strike(&mut conn, account, first, LADDER)
        .await
        .expect("tell");
    let told = notices_for(&mut conn, account).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, notices::kind::STRIKE_RECORDED);
    let payload = told[0].1.clone().expect("payload");
    assert_eq!(payload["strikeCount"], 1);
    assert_eq!(payload["suspendPublishingAt"], 2);
    assert_eq!(payload["threshold"], 3);
    assert!(
        payload["agesOutAt"].is_string(),
        "when it stops counting is part of being told (FR-028)",
    );

    let second = an_upheld_case(&mut conn, account, world).await;
    tell_of_strike(&mut conn, account, second, LADDER)
        .await
        .expect("tell");
    let kinds: Vec<String> = notices_for(&mut conn, account)
        .await
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(
        kinds,
        vec![
            notices::kind::STRIKE_RECORDED,
            notices::kind::STRIKE_RECORDED,
            notices::kind::PUBLISHING_SUSPENDED,
        ],
    );
}

/// A case that does not count is not a strike, and telling of it writes
/// nothing — an accusation is not a strike (FR-027).
#[tokio::test]
async fn a_case_that_does_not_count_tells_nobody_anything() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, _) = an_account_in_a_world();

    tell_of_strike(&mut conn, account, Uuid::now_v7(), LADDER)
        .await
        .expect("tell");
    assert!(notices_for(&mut conn, account).await.is_empty());
}

// ---------------------------------------------------------------------------
// US7: the window, the appeal, and the two remedies (T064–T066)
// ---------------------------------------------------------------------------

/// A ladder whose windows end without a person, so the sweep carries them out.
/// Every sweep below is scoped to one account: the database is shared, and an
/// unscoped sweep under this ladder would disable every account at the
/// threshold in it.
const TIMER_LADDER: Ladder = Ladder {
    requires_human: false,
    ..LADDER
};

/// Three strikes, and a window opened `days_ago` — so a window of thirty days
/// opened forty days ago is ten days past due.
async fn a_window(conn: &mut PgConnection, days_ago: i64) -> (Uuid, AccountTermination) {
    let (account, world) = an_account_in_a_world();
    for _ in 0..3 {
        an_upheld_case(conn, account, world).await;
    }
    let opened = open_termination(
        conn,
        account,
        TIMER_LADDER,
        Utc::now() - chrono::Duration::days(days_ago),
    )
    .await
    .expect("open")
    .expect("three strikes open a window");
    (account, opened)
}

async fn account_exists(conn: &mut PgConnection, account: Uuid) -> bool {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM users WHERE id = $1) AS "exists!""#,
        account
    )
    .fetch_one(conn)
    .await
    .expect("exists")
}

/// T064 / FR-034: an appeal open when the window ends **pauses** the deletion.
/// Deletion is never the outcome of the instance being slow to decide.
#[tokio::test]
async fn an_open_appeal_blocks_deletion_past_the_due_date() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, opened) = a_window(&mut conn, 40).await;
    assert!(opened.disables_account);
    assert!(
        opened.deletion_due_at < Utc::now(),
        "the fixture is past due"
    );

    file_appeal(&mut conn, account, "The work is mine.", Utc::now())
        .await
        .expect("appeal");
    let report = sweep_scoped(&mut conn, TIMER_LADDER, Utc::now(), Some(account))
        .await
        .expect("sweep");

    assert_eq!(report.deleted, 0);
    assert!(
        account_exists(&mut conn, account).await,
        "nothing is deleted while an appeal is open"
    );
}

/// T064: a rejected appeal resumes from the date already fixed. Filing on day
/// twenty-nine bought no second window — the very next sweep carries it out.
#[tokio::test]
async fn a_rejected_appeal_resumes_from_the_date_already_passed() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, opened) = a_window(&mut conn, 40).await;
    let admin = insert_test_user(&mut test_db());

    file_appeal(&mut conn, account, "Please reconsider.", Utc::now())
        .await
        .expect("appeal");
    let rejected = resolve_appeal(
        &mut conn,
        account,
        admin,
        &AppealDecision {
            upheld: false,
            note: Some("The notices were valid.".to_string()),
            overturned_case: None,
        },
        TIMER_LADDER,
        Utc::now(),
    )
    .await
    .expect("reject");
    assert_eq!(
        rejected.deletion_due_at, opened.deletion_due_at,
        "a rejection does not move the date"
    );

    let report = sweep_scoped(&mut conn, TIMER_LADDER, Utc::now(), Some(account))
        .await
        .expect("sweep");
    assert_eq!(report.deleted, 1);
    assert!(
        !account_exists(&mut conn, account).await,
        "real deletion (FR-036)"
    );

    let closed = closed_reason_of(&mut conn, opened.id).await;
    assert_eq!(closed.as_deref(), Some(closed_reason::DELETED));
}

/// T064 / FR-033: an upheld appeal restores the account, cancels the deletion,
/// and removes the strike it overturned.
#[tokio::test]
async fn an_upheld_appeal_restores_and_removes_the_strike() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, _) = a_window(&mut conn, 5).await;
    let admin = insert_test_user(&mut test_db());
    assert!(is_disabled(&mut conn, account).await.expect("disabled"));

    file_appeal(&mut conn, account, "The third was never mine.", Utc::now())
        .await
        .expect("appeal");
    resolve_appeal(
        &mut conn,
        account,
        admin,
        &AppealDecision {
            upheld: true,
            note: None,
            overturned_case: None,
        },
        TIMER_LADDER,
        Utc::now(),
    )
    .await
    .expect("uphold");

    let after = standing_of_pg(&mut conn, account, TIMER_LADDER)
        .await
        .expect("standing");
    assert!(!after.disabled, "restored");
    assert!(after.termination.is_none(), "the window is closed");
    assert_eq!(
        after.strike_count(),
        2,
        "the overturned strike no longer counts"
    );
    assert!(
        notices_for(&mut conn, account)
            .await
            .iter()
            .any(|(kind, payload)| kind == notices::kind::APPEAL_RESOLVED
                && payload.as_ref().is_some_and(|p| p["upheld"] == true)),
        "and the person is told",
    );
}

/// FR-035: a strike that ages past the lookback while an account is disabled
/// is recounted, and the account is restored without anybody asking.
#[tokio::test]
async fn a_strike_ageing_out_while_disabled_restores_the_account() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, opened) = a_window(&mut conn, 5).await;

    let oldest = sqlx::query_scalar!(
        "SELECT case_id FROM content_moderation_actions
         WHERE account_id = $1
         ORDER BY created_at ASC
         LIMIT 1",
        account,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("a case");
    age_case(&mut conn, oldest).await;

    let report = sweep_scoped(&mut conn, TIMER_LADDER, Utc::now(), Some(account))
        .await
        .expect("sweep");
    assert_eq!(report.closed, 1);
    assert!(!is_disabled(&mut conn, account).await.expect("disabled"));

    let reason = closed_reason_of(&mut conn, opened.id).await;
    assert_eq!(reason.as_deref(), Some(closed_reason::STRIKES_AGED_OUT));
    assert!(
        notices_for(&mut conn, account)
            .await
            .iter()
            .any(|(kind, _)| kind == notices::kind::ACCOUNT_RESTORED),
        "told they are back",
    );
}

/// The window opens at the moment of the third strike (FR-030), not at the
/// next sweep — and the notice says when it ends.
#[tokio::test]
async fn the_third_strike_opens_the_window_there_and_then() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, world) = an_account_in_a_world();
    for _ in 0..3 {
        let case = an_upheld_case(&mut conn, account, world).await;
        tell_of_strike(&mut conn, account, case, LADDER)
            .await
            .expect("tell");
    }

    let standing = standing_of_pg(&mut conn, account, LADDER)
        .await
        .expect("standing");
    assert!(standing.disabled);
    let window = standing.termination.expect("open");
    assert!(
        window.requires_human,
        "the shipped default waits for a person"
    );
    let disabled_notice = notices_for(&mut conn, account)
        .await
        .into_iter()
        .find(|(kind, _)| kind == notices::kind::ACCOUNT_DISABLED)
        .expect("told at the start of the window (FR-036)");
    assert!(disabled_notice.1.expect("payload")["deletionDueAt"].is_string());
}

/// T066 / FR-039: the last administrator's window is written, needs a person,
/// and does **not** disable them. With another administrator it is an
/// ordinary window.
#[test]
fn the_last_administrator_is_never_disabled_by_the_counting() {
    assert_eq!(
        termination_terms(TIMER_LADDER, true, 0),
        (false, true),
        "the only administrator: written, a person decides, not disabled",
    );
    assert_eq!(
        termination_terms(TIMER_LADDER, true, 1),
        (true, false),
        "an administrator with a colleague is treated like anybody else",
    );
    assert_eq!(termination_terms(TIMER_LADDER, false, 0), (true, false));
    assert_eq!(
        termination_terms(LADDER, false, 3),
        (true, true),
        "the snapshot follows the setting when FR-039 does not apply",
    );
}

/// An administrator cannot carry out the last administrator's window.
#[tokio::test]
async fn no_administrator_can_delete_the_last_one() {
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
    let (account, world) = an_account_in_a_world();
    for _ in 0..3 {
        an_upheld_case(&mut conn, account, world).await;
    }
    // Written directly with the terms FR-039 gives the last administrator,
    // because making this database hold exactly one would change global state.
    sqlx::query!(
        "INSERT INTO account_terminations
             (id, account_id, opened_at, deletion_due_at, strike_count_at_open,
              requires_human, disables_account)
         VALUES ($1, $2, $3, $4, 3, true, false)",
        Uuid::now_v7(),
        account,
        Utc::now() - chrono::Duration::days(40),
        Utc::now() - chrono::Duration::days(10),
    )
    .execute(&mut *conn)
    .await
    .expect("window");

    let refused = execute_by_administrator(&mut conn, account, Utc::now()).await;
    assert!(refused.is_err());
    assert!(account_exists(&mut conn, account).await);
    assert!(!is_disabled(&mut conn, account).await.expect("disabled"));
}

/// T065 / FR-032: downloading writes nothing to the window, and appealing
/// writes nothing to the download — in both orders. Exercising one remedy
/// forfeits nothing of the other.
#[tokio::test]
async fn downloading_and_appealing_leave_each_other_alone_in_either_order() {
    let state = test_app_state();

    let exported = |value: crate::users::UserDataExport| {
        let mut json = serde_json::to_value(value).expect("json");
        json["manifest"]["exported_at"] = serde_json::Value::Null;
        json
    };
    let window_of = async |account: Uuid| -> AccountTermination {
        sqlx::query_as!(
            AccountTermination,
            "SELECT id, account_id, opened_at, deletion_due_at, strike_count_at_open,
                    requires_human, disables_account, appeal_state, appeal_statement,
                    appeal_filed_at, appeal_resolved_at, appeal_resolved_by, appeal_note,
                    closed_at, closed_reason
             FROM account_terminations WHERE account_id = $1 LIMIT 1",
            account,
        )
        .fetch_one(&state.pg)
        .await
        .expect("window")
    };

    for appeal_first in [false, true] {
        let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
        let (account, _) = a_window(&mut conn, 5).await;
        drop(conn);

        let download = || crate::users::export_user_data_payload(&state, account);
        let appeal = async || {
            let mut conn = crate::db::acquire(&state.pg).await.expect("conn");
            file_appeal(&mut conn, account, "Mine.", Utc::now())
                .await
                .expect("appeal");
        };

        let before_download = exported(download().await.expect("export"));
        if appeal_first {
            appeal().await;
        }
        let window_before = window_of(account).await;

        let after_download = exported(download().await.expect("export"));
        assert_eq!(
            window_of(account).await,
            window_before,
            "downloading moved nothing in the window (appeal first: {appeal_first})",
        );

        if !appeal_first {
            appeal().await;
        }
        assert_eq!(
            exported(download().await.expect("export")),
            after_download,
            "appealing changed nothing in the download (appeal first: {appeal_first})",
        );
        assert_eq!(before_download, after_download);
    }
}

/// Spec 109 T019: the sqlx twin answers what `is_disabled_sync` answers, for
/// an account with no window, a disabling one, a non-disabling one and a
/// closed one.
#[tokio::test]
async fn the_sqlx_is_disabled_answers_what_the_diesel_one_answers() {
    let state = test_app_state();
    let accounts: Vec<(Uuid, bool)> = {
        let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
        let mut accounts = Vec::new();
        for (window, disables, closed) in [
            (false, false, false),
            (true, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let account = insert_test_user(&mut test_db());
            if window {
                sqlx::query!(
                    "INSERT INTO account_terminations
                         (id, account_id, deletion_due_at, strike_count_at_open,
                          requires_human, disables_account, closed_at, closed_reason)
                     VALUES ($1, $2, $3, 3, true, $4, $5, $6)",
                    Uuid::now_v7(),
                    account,
                    Utc::now() + chrono::Duration::days(30),
                    disables,
                    closed.then(Utc::now),
                    closed.then_some("admin_reversed"),
                )
                .execute(&mut *conn)
                .await
                .expect("window");
            }
            accounts.push((account, disables && !closed));
        }
        accounts
    };

    let mut pg = crate::db::acquire(&state.pg).await.expect("pg");
    for (account, expected) in accounts {
        let by_diesel = {
            let mut conn = state.db_pool.get().expect("connection");
            sync::is_disabled_sync(&mut conn, account).expect("diesel")
        };
        let by_sqlx = is_disabled(&mut pg, account).await.expect("sqlx");
        assert_eq!(by_diesel, expected);
        assert_eq!(by_sqlx, by_diesel);
    }
}
