//! Spec 015: DMCA moderation status/history queries. See
//! contracts/graphql-moderation.md.

use async_graphql::Context;
use uuid::Uuid;

use crate::graphql::types::{
    GraphQLModerationAction, GraphQLModerationCase, ModerationActionType, ModerationEntityType,
};
use crate::graphql::*;
use crate::models::ContentModerationAction;
use crate::moderation::{repeat_infringer_lookback_days, repeat_infringer_threshold};
use crate::state::AppState;

async fn load_case_events(
    pool: &sqlx::PgPool,
    case_id: Uuid,
) -> Result<Vec<ContentModerationAction>, sqlx::Error> {
    sqlx::query_as!(
        ContentModerationAction,
        r#"SELECT id, case_id, action_type, entity_type, entity_id, world_id, account_id,
                  claimant_name, claimant_contact, copyrighted_work_description,
                  infringing_material_location, good_faith_statement, accuracy_statement,
                  signature, validity_result,
                  missing_elements AS "missing_elements: Vec<Option<String>>",
                  counter_notice_id, restoration_due_at, created_at, created_by
           FROM content_moderation_actions
           WHERE case_id = $1
           ORDER BY created_at ASC"#,
        case_id,
    )
    .fetch_all(pool)
    .await
}

fn to_graphql_case(events: Vec<ContentModerationAction>) -> Option<GraphQLModerationCase> {
    let last = events.last()?;
    let entity_type = ModerationEntityType::from_db_str(&last.entity_type)?;
    let current_status = ModerationActionType::from_db_str(&last.action_type)?;
    Some(GraphQLModerationCase {
        case_id: last.case_id,
        entity_type,
        entity_id: last.entity_id,
        world_id: last.world_id,
        current_status,
        events: events
            .into_iter()
            .map(GraphQLModerationAction::from)
            .collect(),
    })
}

/// Testable core of `ModerationQuery::moderation_status` — a thin wrapper
/// over the shared enforcement primitive, exposed for direct client
/// queries even though every content resolver also calls this
/// internally (contracts/graphql-moderation.md).
pub async fn moderation_status_impl(
    state: &AppState,
    entity_type: ModerationEntityType,
    entity_id: Uuid,
) -> GraphQLResult<Option<ModerationActionType>> {
    let status =
        crate::moderation::effective_status(state, entity_type.as_db_str(), entity_id).await?;
    Ok(status.and_then(|s| ModerationActionType::from_db_str(&s)))
}

/// Testable core of `ModerationQuery::moderation_case`.
pub async fn moderation_case_impl(
    state: &AppState,
    case_id: Uuid,
) -> GraphQLResult<Option<GraphQLModerationCase>> {
    let events = load_case_events(&state.pg, case_id)
        .await
        .map_err(|_| Error::new("Failed to load case"))?;

    Ok(to_graphql_case(events))
}

/// Testable core of `ModerationQuery::moderation_history_for_account`.
pub async fn moderation_history_for_account_impl(
    state: &AppState,
    account_id: Uuid,
) -> GraphQLResult<Vec<GraphQLModerationCase>> {
    let rows = sqlx::query_as!(
        ContentModerationAction,
        r#"SELECT id, case_id, action_type, entity_type, entity_id, world_id, account_id,
                  claimant_name, claimant_contact, copyrighted_work_description,
                  infringing_material_location, good_faith_statement, accuracy_statement,
                  signature, validity_result,
                  missing_elements AS "missing_elements: Vec<Option<String>>",
                  counter_notice_id, restoration_due_at, created_at, created_by
           FROM content_moderation_actions
           WHERE account_id = $1
           ORDER BY created_at ASC"#,
        account_id,
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load account moderation history"))?;

    let mut by_case: std::collections::BTreeMap<Uuid, Vec<ContentModerationAction>> =
        std::collections::BTreeMap::new();
    for row in rows {
        by_case.entry(row.case_id).or_default().push(row);
    }

    Ok(by_case.into_values().filter_map(to_graphql_case).collect())
}

/// Testable core of `ModerationQuery::repeat_infringer_flags` (FR-009): the
/// accounts at or over the configured threshold.
///
/// What counts as a strike is `moderation::strikes_by_account`'s to say, not
/// this function's (spec 039 T057) — the standing ladder reads the same
/// definition, so the flag and the consequence cannot disagree.
pub async fn repeat_infringer_flags_impl(state: &AppState) -> GraphQLResult<Vec<Uuid>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let lookback_days = repeat_infringer_lookback_days();
    let threshold = repeat_infringer_threshold();

    let strikes = crate::moderation::strikes_by_account_pg(&mut conn, None, lookback_days)
        .await
        .map_err(|_| Error::new("Failed to load moderation history"))?;

    Ok(strikes
        .into_iter()
        .filter(|(_, held)| held.len() as i64 >= threshold)
        .map(|(account_id, _)| account_id)
        .collect())
}

#[derive(Default)]
pub struct ModerationQuery;

#[async_graphql::Object]
impl ModerationQuery {
    async fn moderation_status(
        &self,
        ctx: &Context<'_>,
        entity_type: ModerationEntityType,
        entity_id: Uuid,
    ) -> GraphQLResult<Option<ModerationActionType>> {
        let state = app_state(ctx)?;
        moderation_status_impl(state, entity_type, entity_id).await
    }

    async fn moderation_case(
        &self,
        ctx: &Context<'_>,
        case_id: Uuid,
    ) -> GraphQLResult<Option<GraphQLModerationCase>> {
        let state = app_state(ctx)?;
        admin_user(ctx)?;
        moderation_case_impl(state, case_id).await
    }

    /// The pictures painted from the reference picture a case is about, or
    /// from copies of it (spec 129). Empty for any other case.
    async fn moderation_case_pictures(
        &self,
        ctx: &Context<'_>,
        case_id: Uuid,
    ) -> GraphQLResult<Vec<crate::picture_references::takedown::PictureMadeFromReference>> {
        let state = app_state(ctx)?;
        admin_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        crate::picture_references::takedown::made_from(&mut conn, case_id)
            .await
            .map_err(|_| Error::new("Failed to load the pictures made from it"))
    }

    async fn moderation_history_for_account(
        &self,
        ctx: &Context<'_>,
        account_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLModerationCase>> {
        let state = app_state(ctx)?;
        admin_user(ctx)?;
        moderation_history_for_account_impl(state, account_id).await
    }

    async fn repeat_infringer_flags(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<Uuid>> {
        let state = app_state(ctx)?;
        admin_user(ctx)?;
        // Spec 039 T072: the standing sweep runs where an administrator looks,
        // so what they see is current — and so nothing depends on the five-
        // minute tick, including a test.
        crate::moderation::standing::run_due_standing_work(state)
            .await
            .map_err(Error::new)?;
        repeat_infringer_flags_impl(state).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::mutations_moderation::{
        SubmitTakedownNoticeInput, submit_takedown_notice_impl,
    };
    use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
    use crate::test_support::test_app_state;

    #[tokio::test]
    async fn moderation_status_reflects_a_disabled_entity() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        let item_id = crate::graphql::mutations_items::create_item_impl(
            &state,
            owner_id,
            false,
            crate::graphql::mutations_items::CreateItemInput {
                world_id,
                name: "Infringing Sword".to_string(),
                description: None,
            },
        )
        .await
        .unwrap()
        .id;

        submit_takedown_notice_impl(
            &state,
            SubmitTakedownNoticeInput {
                entity_type: ModerationEntityType::WorldItem,
                entity_id: item_id,
                claimant_name: "Acme".to_string(),
                claimant_contact: "legal@acme.example".to_string(),
                copyrighted_work_description: "Acme Sourcebook".to_string(),
                infringing_material_location: item_id.to_string(),
                good_faith_statement: true,
                accuracy_statement: true,
                signature: "Jane".to_string(),
            },
        )
        .await
        .unwrap();

        let status = moderation_status_impl(&state, ModerationEntityType::WorldItem, item_id)
            .await
            .unwrap();
        assert_eq!(status, Some(ModerationActionType::ContentDisabled));
    }

    #[tokio::test]
    async fn repeat_infringer_flags_includes_accounts_at_threshold() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        // Default threshold is 3 (moderation::repeat_infringer_threshold).
        for i in 0..3 {
            let item_id = crate::graphql::mutations_items::create_item_impl(
                &state,
                owner_id,
                false,
                crate::graphql::mutations_items::CreateItemInput {
                    world_id,
                    name: format!("Infringing Item {i}"),
                    description: None,
                },
            )
            .await
            .unwrap()
            .id;

            submit_takedown_notice_impl(
                &state,
                SubmitTakedownNoticeInput {
                    entity_type: ModerationEntityType::WorldItem,
                    entity_id: item_id,
                    claimant_name: "Acme".to_string(),
                    claimant_contact: "legal@acme.example".to_string(),
                    copyrighted_work_description: "Acme Sourcebook".to_string(),
                    infringing_material_location: item_id.to_string(),
                    good_faith_statement: true,
                    accuracy_statement: true,
                    signature: "Jane".to_string(),
                },
            )
            .await
            .unwrap();
        }

        let flags = repeat_infringer_flags_impl(&state).await.unwrap();
        assert!(
            flags.contains(&owner_id),
            "an account with 3 upheld takedowns should be flagged (default threshold)"
        );
    }
}
