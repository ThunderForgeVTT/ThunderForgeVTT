//! Spec 015: DMCA notice-and-takedown content moderation.
//!
//! `effective_status` is the single enforcement primitive every content
//! read path (actors, items, lore) must consult before returning data —
//! see contracts/graphql-moderation.md's enforcement contract. Auto-
//! restoration (FR-007) is evaluated lazily here rather than via a
//! background job: the first read after `restoration_due_at` has passed
//! with no intervening `resolveModerationCase` call materializes a real
//! `content_restored` row before returning, so the audit trail stays
//! complete without new scheduler infrastructure (see tasks.md's header
//! note and research.md R3).

pub mod reach;
pub mod standing;
pub mod validation;

use chrono::Utc;
use uuid::Uuid;

use crate::models::ContentModerationAction;
use crate::state::AppState;
use async_graphql::{Error, Result as GraphQLResult};

/// Config: how many days a claimant has to file further legal action
/// after a counter-notice is forwarded before content auto-restores
/// (17 U.S.C. § 512(g)(2)(C); research.md R3 — a policy value, not an
/// engineering constant, hence env-configurable).
pub fn counter_notice_waiting_period_days() -> i64 {
    std::env::var("MODERATION_COUNTER_NOTICE_WAITING_PERIOD_DAYS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(14)
}

/// Config: how many days back to look when counting an account's
/// unresolved-in-their-favor takedown cases for repeat-infringer
/// evaluation (FR-009).
pub fn repeat_infringer_lookback_days() -> i64 {
    std::env::var("MODERATION_REPEAT_INFRINGER_LOOKBACK_DAYS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(365)
}

/// Config: how many upheld, non-restored cases within the lookback
/// window flags an account for the repeat-infringer review/termination
/// path.
pub fn repeat_infringer_threshold() -> i64 {
    std::env::var("MODERATION_REPEAT_INFRINGER_THRESHOLD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3)
}

/// One strike: an upheld takedown that was not restored (FR-027).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strike {
    pub case_id: Uuid,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub world_id: Uuid,
    /// When the case last became upheld — the moment its lookback runs from.
    pub recorded_at: chrono::DateTime<Utc>,
}

/// Whether a case whose latest event is `action` counts as a strike.
///
/// Only a disabling outcome counts. A notice still under counter-notice review,
/// a restored case and a rejected notice all end on an event that is not one of
/// these — which is how an accusation stays not-a-strike, and how a withdrawn
/// notice or a successful counter-notice removes one.
pub fn counts_as_strike(action: &str) -> bool {
    action == action_type::CONTENT_DISABLED || action == action_type::CONTENT_REMAINS_DISABLED
}

/// Every account's strikes inside the lookback, each account's oldest first.
///
/// **The one definition of a strike** (FR-027). `repeatInfringerFlags` and the
/// standing ladder both read it, so the flag and the consequence cannot drift
/// apart. Each case is judged by its latest event within the lookback; `only`
/// narrows to one account without changing that rule, because every event on a
/// case carries the same `account_id`.
pub async fn strikes_by_account_pg(
    conn: &mut sqlx::PgConnection,
    only: Option<Uuid>,
    lookback_days: i64,
) -> Result<std::collections::BTreeMap<Uuid, Vec<Strike>>, sqlx::Error> {
    let cutoff = Utc::now() - chrono::Duration::days(lookback_days);
    let rows = sqlx::query_as!(
        ContentModerationAction,
        r#"SELECT id, case_id, action_type, entity_type, entity_id, world_id, account_id,
                  claimant_name, claimant_contact, copyrighted_work_description,
                  infringing_material_location, good_faith_statement, accuracy_statement,
                  signature, validity_result,
                  missing_elements AS "missing_elements: Vec<Option<String>>",
                  counter_notice_id, restoration_due_at, created_at, created_by
           FROM content_moderation_actions
           WHERE created_at >= $1
             AND account_id IS NOT NULL
             AND ($2::uuid IS NULL OR account_id = $2)
           ORDER BY created_at ASC"#,
        cutoff,
        only,
    )
    .fetch_all(conn)
    .await?;
    Ok(strikes_from_rows(rows))
}

/// Each case judged by its latest event, oldest event first in `rows`.
fn strikes_from_rows(
    rows: Vec<ContentModerationAction>,
) -> std::collections::BTreeMap<Uuid, Vec<Strike>> {
    let mut latest: std::collections::BTreeMap<Uuid, ContentModerationAction> =
        std::collections::BTreeMap::new();
    for row in rows {
        latest
            .entry(row.case_id)
            .and_modify(|existing| {
                if row.created_at > existing.created_at {
                    *existing = row.clone();
                }
            })
            .or_insert(row);
    }

    let mut strikes: std::collections::BTreeMap<Uuid, Vec<Strike>> =
        std::collections::BTreeMap::new();
    for case in latest.into_values() {
        if !counts_as_strike(&case.action_type) {
            continue;
        }
        let Some(account_id) = case.account_id else {
            continue;
        };
        strikes.entry(account_id).or_default().push(Strike {
            case_id: case.case_id,
            entity_type: case.entity_type,
            entity_id: case.entity_id,
            world_id: case.world_id,
            recorded_at: case.created_at,
        });
    }
    for list in strikes.values_mut() {
        list.sort_by_key(|strike| strike.recorded_at);
    }
    strikes
}

/// One account's strikes inside the lookback, oldest first.
pub async fn strikes_of_pg(
    conn: &mut sqlx::PgConnection,
    account_id: Uuid,
    lookback_days: i64,
) -> Result<Vec<Strike>, sqlx::Error> {
    Ok(strikes_by_account_pg(conn, Some(account_id), lookback_days)
        .await?
        .remove(&account_id)
        .unwrap_or_default())
}

/// How many strikes one account holds under the lookback in force.
pub async fn strike_count_pg(
    conn: &mut sqlx::PgConnection,
    account_id: Uuid,
) -> Result<i64, sqlx::Error> {
    Ok(
        strikes_of_pg(conn, account_id, repeat_infringer_lookback_days())
            .await?
            .len() as i64,
    )
}

/// Action-type string constants — kept centralized so every module that
/// writes/reads `action_type` uses the exact same literal (data-model.md's
/// enum, stored as plain text like this codebase's other status columns).
pub mod action_type {
    pub const NOTICE_RECEIVED: &str = "notice_received";
    pub const NOTICE_REJECTED_INCOMPLETE: &str = "notice_rejected_incomplete";
    pub const CONTENT_DISABLED: &str = "content_disabled";
    pub const COUNTER_NOTICE_RECEIVED: &str = "counter_notice_received";
    pub const COUNTER_NOTICE_FORWARDED: &str = "counter_notice_forwarded";
    pub const CONTENT_RESTORED: &str = "content_restored";
    pub const CONTENT_REMAINS_DISABLED: &str = "content_remains_disabled";
    /// Spec 039 FR-023: an adopted copy, disabled because its source was taken
    /// down (`reach::fan_out_disable`). Hidden exactly as `content_disabled`
    /// is, and never a strike: `counts_as_strike` does not name it, and the
    /// child case it opens carries no account.
    pub const CONTENT_DISABLED_AS_COPY: &str = "content_disabled_as_copy";
}

/// Whether an `action_type` means "this entity's real content should not
/// be shown" — the single source of truth the enforcement contract in
/// contracts/graphql-moderation.md depends on.
fn is_disabled_status(action_type: &str) -> bool {
    matches!(
        action_type,
        action_type::CONTENT_DISABLED
            | action_type::CONTENT_REMAINS_DISABLED
            | action_type::CONTENT_DISABLED_AS_COPY
    )
}

/// Loads the most recent moderation event for `(entity_type, entity_id)`
/// across all its cases (there should only ever be one active case per
/// entity, but this always takes the latest event overall to be safe).
async fn latest_event_pg(
    conn: &mut sqlx::PgConnection,
    entity_type: &str,
    entity_id: Uuid,
) -> Result<Option<ContentModerationAction>, sqlx::Error> {
    sqlx::query_as!(
        ContentModerationAction,
        r#"SELECT id, case_id, action_type, entity_type, entity_id, world_id, account_id,
                  claimant_name, claimant_contact, copyrighted_work_description,
                  infringing_material_location, good_faith_statement, accuracy_statement,
                  signature, validity_result,
                  missing_elements AS "missing_elements: Vec<Option<String>>",
                  counter_notice_id, restoration_due_at, created_at, created_by
           FROM content_moderation_actions
           WHERE entity_type = $1 AND entity_id = $2
           ORDER BY created_at DESC
           LIMIT 1"#,
        entity_type,
        entity_id,
    )
    .fetch_optional(conn)
    .await
}

/// The enforcement primitive (contracts/graphql-moderation.md's
/// `moderationStatus` query, and every content read path's gate).
/// Returns `None` when the entity is fully visible (no case, or its
/// latest event is `content_restored`/`notice_rejected_incomplete`);
/// `Some(action_type::CONTENT_DISABLED)` or
/// `Some(action_type::CONTENT_REMAINS_DISABLED)` when it must be hidden
/// from list queries / placeholder'd in single-entity queries.
pub async fn effective_status(
    state: &AppState,
    entity_type: &str,
    entity_id: Uuid,
) -> GraphQLResult<Option<String>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    effective_status_pg(&mut conn, entity_type, entity_id)
        .await
        .map_err(|_| Error::new("Failed to load moderation status"))
}

/// [`effective_status`], on a connection the caller already holds — a scene
/// path, or a transaction. The same rule, not a copy of it — the async form
/// is a wrapper around this — including the lazy restoration it writes and
/// the adopter's notice that restoration sends ([`reach::tell_of_restoration`]),
/// so the restoration cannot happen on one path and not the other.
pub async fn effective_status_pg(
    conn: &mut sqlx::PgConnection,
    entity_type: &str,
    entity_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let Some(event) = latest_event_pg(conn, entity_type, entity_id).await? else {
        return Ok(None);
    };

    // Lazy auto-restoration: a forwarded counter-notice whose waiting
    // period has elapsed, with no newer event recorded, restores now.
    if event.action_type == action_type::COUNTER_NOTICE_FORWARDED {
        if let Some(due_at) = event.restoration_due_at
            && Utc::now() >= due_at
        {
            sqlx::query!(
                "INSERT INTO content_moderation_actions
                     (case_id, action_type, entity_type, entity_id, world_id, account_id,
                      claimant_name, claimant_contact, copyrighted_work_description,
                      infringing_material_location, good_faith_statement, accuracy_statement,
                      signature, validity_result, missing_elements, counter_notice_id,
                      restoration_due_at, created_by)
                 VALUES ($1, $2, $3, $4, $5, NULL, '', '', '', '', false, false, '',
                         NULL, NULL, NULL, NULL, NULL)",
                event.case_id,
                action_type::CONTENT_RESTORED,
                event.entity_type,
                event.entity_id,
                event.world_id,
            )
            .execute(&mut *conn)
            .await?;
            // Spec 039 FR-023d: a copy that comes back with its source is
            // announced to its adopter. Any other case returns quietly.
            reach::tell_of_restoration(conn, event.case_id, &event.entity_type, event.entity_id)
                .await?;

            return Ok(None);
        }
        // Waiting period not yet elapsed: content stays disabled while forwarded.
        return Ok(Some(action_type::CONTENT_DISABLED.to_string()));
    }

    if is_disabled_status(&event.action_type) {
        Ok(Some(event.action_type))
    } else {
        Ok(None)
    }
}

/// The `case_id` of the entity's currently-active disabling case, if any —
/// used so an owner-facing moderation placeholder can link straight into
/// `submitCounterNotice` (FR-005) without a separate staff-only lookup.
/// Mirrors `effective_status`'s "is this entity disabled right now" logic
/// but returns the case identity instead of just a boolean/status string.
pub async fn active_case_id(
    state: &AppState,
    entity_type: &str,
    entity_id: Uuid,
) -> GraphQLResult<Option<Uuid>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let latest = latest_event_pg(&mut conn, entity_type, entity_id)
        .await
        .map_err(|_| Error::new("Failed to load moderation status"))?;

    let Some(event) = latest else {
        return Ok(None);
    };

    if is_disabled_status(&event.action_type)
        || event.action_type == action_type::COUNTER_NOTICE_FORWARDED
    {
        Ok(Some(event.case_id))
    } else {
        Ok(None)
    }
}

/// Filters a list of rows down to only those NOT currently
/// moderation-disabled (contracts/graphql-moderation.md's "list queries
/// exclude the entity entirely" enforcement rule). `id_of` extracts each
/// row's id; volume is expected to be low (a world's own content, not a
/// platform-wide table — research.md R5), so a per-row `effective_status`
/// check (itself a single indexed lookup) is simple and correct rather
/// than a more complex batched query.
pub async fn filter_visible<T>(
    state: &AppState,
    entity_type: &str,
    rows: Vec<T>,
    id_of: impl Fn(&T) -> Uuid,
) -> GraphQLResult<Vec<T>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    filter_visible_on(&mut conn, entity_type, rows, id_of).await
}

/// [`filter_visible`] on a connection the caller already holds. A request
/// that still holds its connection must use this: asking the pool for a
/// second one meanwhile waits on itself under load (spec 109 T043).
pub async fn filter_visible_on<T>(
    conn: &mut sqlx::PgConnection,
    entity_type: &str,
    rows: Vec<T>,
    id_of: impl Fn(&T) -> Uuid,
) -> GraphQLResult<Vec<T>> {
    let mut visible = Vec::with_capacity(rows.len());
    for row in rows {
        let id = id_of(&row);
        let status = effective_status_pg(&mut *conn, entity_type, id)
            .await
            .map_err(|_| Error::new("Failed to load moderation status"))?;
        if status.is_none() {
            visible.push(row);
        }
    }
    Ok(visible)
}

/// Which of these are taken down. Asks only about the ones that ever had a
/// case, which is hardly ever any, so a long list costs one query.
pub async fn taken_down_among_pg(
    conn: &mut sqlx::PgConnection,
    entity_type: &str,
    ids: &[Uuid],
) -> Result<std::collections::HashSet<Uuid>, sqlx::Error> {
    let mut taken_down = std::collections::HashSet::new();
    if ids.is_empty() {
        return Ok(taken_down);
    }
    let with_a_case = sqlx::query_scalar!(
        "SELECT DISTINCT entity_id FROM content_moderation_actions
         WHERE entity_type = $1 AND entity_id = ANY($2)",
        entity_type,
        ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    for id in with_a_case {
        if effective_status_pg(&mut *conn, entity_type, id)
            .await?
            .is_some()
        {
            taken_down.insert(id);
        }
    }
    Ok(taken_down)
}

#[cfg(test)]
#[path = "scene_tests.rs"]
mod scene_tests;

#[cfg(test)]
#[path = "play_pause_hook_tests.rs"]
mod play_pause_hook_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_app_state;
    use chrono::Duration;

    async fn insert_event(
        conn: &mut sqlx::PgConnection,
        case_id: Uuid,
        action: &str,
        entity_type: &str,
        entity_id: Uuid,
        world_id: Uuid,
        restoration_due_at: Option<chrono::DateTime<chrono::Utc>>,
    ) {
        sqlx::query!(
            "INSERT INTO content_moderation_actions
                 (case_id, action_type, entity_type, entity_id, world_id, account_id,
                  claimant_name, claimant_contact, copyrighted_work_description,
                  infringing_material_location, good_faith_statement, accuracy_statement,
                  signature, validity_result, missing_elements, counter_notice_id,
                  restoration_due_at, created_by)
             VALUES ($1, $2, $3, $4, $5, NULL, 'Acme Corp', 'legal@acme.example',
                     'Acme Sourcebook Vol. 1', $6, true, true, 'Jane Claimant', 'valid',
                     NULL, NULL, $7, NULL)",
            case_id,
            action,
            entity_type,
            entity_id,
            world_id,
            entity_id.to_string(),
            restoration_due_at,
        )
        .execute(conn)
        .await
        .expect("failed to insert test moderation event");
    }

    #[tokio::test]
    async fn no_case_means_fully_visible() {
        let state = test_app_state();
        let status = effective_status(&state, "world_actor", Uuid::now_v7())
            .await
            .expect("query should not error");
        assert!(status.is_none());
    }

    #[tokio::test]
    async fn disabled_entity_reports_content_disabled() {
        let state = test_app_state();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let entity_id = Uuid::now_v7();
        let world_id = Uuid::now_v7();
        let case_id = Uuid::now_v7();
        insert_event(
            &mut conn,
            case_id,
            action_type::NOTICE_RECEIVED,
            "world_actor",
            entity_id,
            world_id,
            None,
        )
        .await;
        insert_event(
            &mut conn,
            case_id,
            action_type::CONTENT_DISABLED,
            "world_actor",
            entity_id,
            world_id,
            None,
        )
        .await;
        drop(conn);

        let status = effective_status(&state, "world_actor", entity_id)
            .await
            .expect("query should not error");
        assert_eq!(status.as_deref(), Some(action_type::CONTENT_DISABLED));
    }

    #[tokio::test]
    async fn forwarded_counter_notice_past_due_auto_restores() {
        let state = test_app_state();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let entity_id = Uuid::now_v7();
        let world_id = Uuid::now_v7();
        let case_id = Uuid::now_v7();
        insert_event(
            &mut conn,
            case_id,
            action_type::CONTENT_DISABLED,
            "world_item",
            entity_id,
            world_id,
            None,
        )
        .await;
        insert_event(
            &mut conn,
            case_id,
            action_type::COUNTER_NOTICE_FORWARDED,
            "world_item",
            entity_id,
            world_id,
            Some(Utc::now() - Duration::days(1)),
        )
        .await;
        drop(conn);

        let status = effective_status(&state, "world_item", entity_id)
            .await
            .expect("query should not error");
        assert!(
            status.is_none(),
            "past-due forwarded case should auto-restore"
        );

        // The restoration should now be a real, durable event.
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let latest = latest_event_pg(&mut conn, "world_item", entity_id)
            .await
            .expect("load should succeed")
            .expect("a latest event must exist");
        assert_eq!(latest.action_type, action_type::CONTENT_RESTORED);
    }

    #[tokio::test]
    async fn forwarded_counter_notice_not_yet_due_stays_disabled() {
        let state = test_app_state();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let entity_id = Uuid::now_v7();
        let world_id = Uuid::now_v7();
        let case_id = Uuid::now_v7();
        insert_event(
            &mut conn,
            case_id,
            action_type::CONTENT_DISABLED,
            "world_lore_entry",
            entity_id,
            world_id,
            None,
        )
        .await;
        insert_event(
            &mut conn,
            case_id,
            action_type::COUNTER_NOTICE_FORWARDED,
            "world_lore_entry",
            entity_id,
            world_id,
            Some(Utc::now() + Duration::days(5)),
        )
        .await;
        drop(conn);

        let status = effective_status(&state, "world_lore_entry", entity_id)
            .await
            .expect("query should not error");
        assert_eq!(status.as_deref(), Some(action_type::CONTENT_DISABLED));
    }

    #[tokio::test]
    async fn content_remains_disabled_blocks_auto_restoration() {
        let state = test_app_state();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let entity_id = Uuid::now_v7();
        let world_id = Uuid::now_v7();
        let case_id = Uuid::now_v7();
        insert_event(
            &mut conn,
            case_id,
            action_type::CONTENT_DISABLED,
            "world_actor",
            entity_id,
            world_id,
            None,
        )
        .await;
        insert_event(
            &mut conn,
            case_id,
            action_type::COUNTER_NOTICE_FORWARDED,
            "world_actor",
            entity_id,
            world_id,
            Some(Utc::now() - Duration::days(1)),
        )
        .await;
        insert_event(
            &mut conn,
            case_id,
            action_type::CONTENT_REMAINS_DISABLED,
            "world_actor",
            entity_id,
            world_id,
            None,
        )
        .await;
        drop(conn);

        let status = effective_status(&state, "world_actor", entity_id)
            .await
            .expect("query should not error");
        assert_eq!(
            status.as_deref(),
            Some(action_type::CONTENT_REMAINS_DISABLED),
            "an explicit staff resolution after forwarding must block auto-restoration"
        );
    }
}
