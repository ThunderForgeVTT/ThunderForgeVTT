//! Spec 015: DMCA takedown notice / counter-notice / staff-resolution
//! mutations. See contracts/graphql-moderation.md.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::types::{
    GraphQLModerationAction, GraphQLModerationCase, ModerationActionType, ModerationEntityType,
};
use crate::graphql::{app_state, authenticated_user};
use crate::models::{ContentModerationAction, NewContentModerationAction};
use crate::moderation::validation::{
    CounterNoticeFields, TakedownNoticeFields, validate_counter_notice, validate_takedown_notice,
};
use crate::moderation::{action_type, counter_notice_waiting_period_days};
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct SubmitTakedownNoticeInput {
    pub entity_type: ModerationEntityType,
    pub entity_id: Uuid,
    pub claimant_name: String,
    pub claimant_contact: String,
    pub copyrighted_work_description: String,
    pub infringing_material_location: String,
    pub good_faith_statement: bool,
    pub accuracy_statement: bool,
    pub signature: String,
}

#[derive(InputObject, Debug, Clone)]
pub struct SubmitCounterNoticeInput {
    pub case_id: Uuid,
    pub removed_material_description: String,
    pub good_faith_mistake_statement: bool,
    pub consent_to_jurisdiction: bool,
    pub contact_information: String,
    pub signature: String,
}

/// Resolves `(entity_type, entity_id)` to its owning `(world_id,
/// account_id)` by querying the matching content table directly —
/// denormalized onto every `content_moderation_actions` row at write
/// time (data-model.md), since the moderation table itself carries no
/// FK to any content table.
async fn resolve_entity_owner(
    conn: &mut PgConnection,
    entity_type: ModerationEntityType,
    entity_id: Uuid,
) -> Result<(Uuid, Option<Uuid>), String> {
    match entity_type {
        ModerationEntityType::WorldActor => sqlx::query!(
            "SELECT world_id, created_by FROM world_actors WHERE id = $1 LIMIT 1",
            entity_id
        )
        .fetch_one(conn)
        .await
        .map(|row| (row.world_id, Some(row.created_by)))
        .map_err(|_| "Actor not found".to_string()),
        ModerationEntityType::WorldItem => sqlx::query!(
            "SELECT world_id, created_by FROM world_items WHERE id = $1 LIMIT 1",
            entity_id
        )
        .fetch_one(conn)
        .await
        .map(|row| (row.world_id, Some(row.created_by)))
        .map_err(|_| "Item not found".to_string()),
        ModerationEntityType::WorldLoreEntry => sqlx::query!(
            "SELECT world_id, created_by FROM world_lore_entries WHERE id = $1 LIMIT 1",
            entity_id
        )
        .fetch_one(conn)
        .await
        .map(|row| (row.world_id, Some(row.created_by)))
        .map_err(|_| "Lore entry not found".to_string()),
        // Spec 025 (T010): abilities are moderatable at individual-entry
        // granularity, per spec 015 FR-010.
        ModerationEntityType::WorldAbility => sqlx::query!(
            "SELECT world_id, created_by FROM world_abilities WHERE id = $1 LIMIT 1",
            entity_id
        )
        .fetch_one(conn)
        .await
        .map(|row| (row.world_id, Some(row.created_by)))
        .map_err(|_| "Ability not found".to_string()),
        // Spec 015 T042. `owner_id` is the account that made the scene — a
        // copied scene's is its copier (`scene_copy.rs`) — so the strike falls
        // where the others' `created_by` puts it.
        ModerationEntityType::Scene => sqlx::query!(
            "SELECT world_id, owner_id FROM scenes WHERE scene_id = $1 LIMIT 1",
            entity_id
        )
        .fetch_one(conn)
        .await
        .map(|row| (row.world_id, Some(row.owner_id)))
        .map_err(|_| "Scene not found".to_string()),
        // Spec 129: whoever approved the picture.
        ModerationEntityType::PictureReference => sqlx::query!(
            "SELECT world_id, created_by FROM picture_reference_versions WHERE id = $1",
            entity_id
        )
        .fetch_one(conn)
        .await
        .map(|row| (row.world_id, row.created_by))
        .map_err(|_| "Reference picture not found".to_string()),
    }
}

async fn load_case_events(
    conn: &mut PgConnection,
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
    .fetch_all(conn)
    .await
}

/// The latest event of a case, or `None` when there is no such case.
async fn last_case_event(
    conn: &mut PgConnection,
    case_id: Uuid,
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
           WHERE case_id = $1
           ORDER BY created_at DESC
           LIMIT 1"#,
        case_id,
    )
    .fetch_optional(conn)
    .await
}

/// One moderation event, one row.
async fn insert_event(
    conn: &mut PgConnection,
    event: NewContentModerationAction,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO content_moderation_actions
             (case_id, action_type, entity_type, entity_id, world_id, account_id,
              claimant_name, claimant_contact, copyrighted_work_description,
              infringing_material_location, good_faith_statement, accuracy_statement,
              signature, validity_result, missing_elements, counter_notice_id,
              restoration_due_at, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                 $17, $18)",
        event.case_id,
        event.action_type,
        event.entity_type,
        event.entity_id,
        event.world_id,
        event.account_id,
        event.claimant_name,
        event.claimant_contact,
        event.copyrighted_work_description,
        event.infringing_material_location,
        event.good_faith_statement,
        event.accuracy_statement,
        event.signature,
        event.validity_result,
        event.missing_elements.as_deref(),
        event.counter_notice_id,
        event.restoration_due_at,
        event.created_by,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

fn to_graphql_case(events: Vec<ContentModerationAction>) -> GraphQLResult<GraphQLModerationCase> {
    let last = events
        .last()
        .ok_or_else(|| Error::new("Case has no events"))?;
    let case_id = last.case_id;
    let entity_type = ModerationEntityType::from_db_str(&last.entity_type)
        .ok_or_else(|| Error::new("Unknown entity type"))?;
    let entity_id = last.entity_id;
    let world_id = last.world_id;
    let current_status = ModerationActionType::from_db_str(&last.action_type)
        .ok_or_else(|| Error::new("Unknown action type"))?;

    Ok(GraphQLModerationCase {
        case_id,
        entity_type,
        entity_id,
        world_id,
        current_status,
        events: events
            .into_iter()
            .map(GraphQLModerationAction::from)
            .collect(),
    })
}

/// Testable core of `ModerationMutation::submit_takedown_notice`.
/// Public — no auth required (contracts/graphql-moderation.md). A
/// statutorily-incomplete notice is recorded as
/// `notice_rejected_incomplete` (never silently dropped, FR-003) rather
/// than returning a GraphQL error.
pub async fn submit_takedown_notice_impl(
    state: &AppState,
    input: SubmitTakedownNoticeInput,
) -> GraphQLResult<GraphQLModerationCase> {
    let missing = validate_takedown_notice(&TakedownNoticeFields {
        claimant_name: &input.claimant_name,
        claimant_contact: &input.claimant_contact,
        copyrighted_work_description: &input.copyrighted_work_description,
        infringing_material_location: &input.infringing_material_location,
        good_faith_statement: input.good_faith_statement,
        accuracy_statement: input.accuracy_statement,
        signature: &input.signature,
    });

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let entity_type = input.entity_type;
    let entity_id = input.entity_id;
    let case_id = Uuid::now_v7();

    let (events, copies) = async {
        let conn = &mut *conn;
        let (world_id, account_id) = resolve_entity_owner(conn, entity_type, entity_id).await?;
        let event = |action: &str, validity: &str| NewContentModerationAction {
            case_id,
            action_type: action.to_string(),
            entity_type: entity_type.as_db_str().to_string(),
            entity_id,
            world_id,
            account_id,
            claimant_name: input.claimant_name.clone(),
            claimant_contact: input.claimant_contact.clone(),
            copyrighted_work_description: input.copyrighted_work_description.clone(),
            infringing_material_location: input.infringing_material_location.clone(),
            good_faith_statement: input.good_faith_statement,
            accuracy_statement: input.accuracy_statement,
            signature: input.signature.clone(),
            validity_result: Some(validity.to_string()),
            missing_elements: None,
            counter_notice_id: None,
            restoration_due_at: None,
            created_by: None,
        };

        if !missing.is_empty() {
            insert_event(
                conn,
                NewContentModerationAction {
                    missing_elements: Some(missing.clone()),
                    ..event(
                        action_type::NOTICE_REJECTED_INCOMPLETE,
                        "invalid_missing_elements",
                    )
                },
            )
            .await
            .map_err(|e| e.to_string())?;
            return load_case_events(conn, case_id)
                .await
                .map(|events| (events, Vec::new()))
                .map_err(|e| e.to_string());
        }

        insert_event(conn, event(action_type::NOTICE_RECEIVED, "valid"))
            .await
            .map_err(|e| e.to_string())?;
        insert_event(conn, event(action_type::CONTENT_DISABLED, "valid"))
            .await
            .map_err(|e| e.to_string())?;

        // Spec 039 FR-028: the content is disabled, which makes this a
        // strike — and the person is told on this connection, straight
        // after it exists, so nobody reaches a third strike having never
        // heard about the first two.
        if let Some(owner) = account_id {
            crate::moderation::standing::tell_of_strike(
                conn,
                owner,
                case_id,
                crate::moderation::standing::Ladder::from_env(),
            )
            .await
            .map_err(|e| e.to_string())?;
        }

        // Spec 039 FR-022/FR-023: the copies people took go dark with it,
        // each in a child case that is nobody's strike, and each adopter
        // is told they are accused of nothing.
        let copies = crate::moderation::reach::fan_out_disable(
            conn,
            case_id,
            entity_type.as_db_str(),
            entity_id,
            account_id,
        )
        .await?;

        load_case_events(conn, case_id)
            .await
            .map(|events| (events, copies))
            .map_err(|e| e.to_string())
    }
    .await
    .map_err(|e: String| Error::new(e))?;
    drop(conn);

    // Spec 051 FR-030: and if a table is playing that world, an operator is
    // asked whether to pause it. Like the lore hook below, it cannot fail
    // this call.
    crate::play_pause::requests::ask_for_pauses(state, &events, &copies).await;

    // Spec 034 FR-040: the content is disabled and that is done. What follows
    // is about a mirror the platform does not control, and **it cannot fail
    // this call** (FR-040d) — the takedown has already happened, and a
    // repository being unreachable is not a reason to un-happen it.
    //
    // Deliberately after the transaction, and deliberately not a `?`. The hook
    // returns a report rather than a Result precisely so there is nothing here
    // to propagate; the worst it can do is say it could not.
    if entity_type == ModerationEntityType::WorldLoreEntry
        && let Some(disabled) = events
            .iter()
            .find(|e| e.action_type == action_type::CONTENT_DISABLED)
    {
        // The disabling action is what the notice is recorded against. A fresh
        // id here would orphan the record from the takedown that caused it, and
        // "which takedown was this for" is the first question anyone asks of
        // the table a year later.
        let response = crate::lore_sync::takedown_hook::on_content_disabled(
            state,
            disabled.world_id,
            disabled.id,
            chrono::Utc::now().date_naive(),
        )
        .await;

        if let crate::lore_sync::takedown_hook::MirrorResponse::Attempted(outcome) = &response {
            eprintln!("[LoreSync] takedown mirror response: {outcome:?}");
        }
    }

    to_graphql_case(events)
}

/// Testable core of `ModerationMutation::submit_counter_notice`. Requires
/// the caller to be the owning GM/account for the case's world (reuses
/// `is_dm_of_world`, matching every other GM-scoped mutation in this
/// codebase).
pub async fn submit_counter_notice_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: SubmitCounterNoticeInput,
) -> GraphQLResult<GraphQLModerationCase> {
    let missing = validate_counter_notice(&CounterNoticeFields {
        removed_material_description: &input.removed_material_description,
        good_faith_mistake_statement: input.good_faith_mistake_statement,
        consent_to_jurisdiction: input.consent_to_jurisdiction,
        contact_information: &input.contact_information,
        signature: &input.signature,
    });
    if !missing.is_empty() {
        return Err(Error::new(format!(
            "Counter-notice missing required elements: {}",
            missing.join(", ")
        )));
    }

    let case_id = input.case_id;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let last = last_case_event(&mut conn, case_id)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Error::new("Case not found"))?;
    let (world_id, entity_type, entity_id) = (last.world_id, last.entity_type, last.entity_id);
    drop(conn);

    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the content's owning GM may submit a counter-notice for this case",
        ));
    }

    let waiting_days = counter_notice_waiting_period_days();
    let restoration_due_at = chrono::Utc::now() + chrono::Duration::days(waiting_days);

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let events = async {
        let conn = &mut *conn;
        insert_event(
            conn,
            NewContentModerationAction {
                case_id,
                action_type: action_type::COUNTER_NOTICE_RECEIVED.to_string(),
                entity_type: entity_type.clone(),
                entity_id,
                world_id,
                account_id: Some(user_id),
                claimant_name: String::new(),
                claimant_contact: String::new(),
                copyrighted_work_description: String::new(),
                infringing_material_location: input.removed_material_description.clone(),
                good_faith_statement: input.good_faith_mistake_statement,
                accuracy_statement: input.consent_to_jurisdiction,
                signature: input.signature.clone(),
                validity_result: Some("valid".to_string()),
                missing_elements: None,
                counter_notice_id: Some(case_id),
                restoration_due_at: None,
                created_by: Some(user_id),
            },
        )
        .await
        .map_err(|e| e.to_string())?;

        insert_event(
            conn,
            NewContentModerationAction {
                case_id,
                action_type: action_type::COUNTER_NOTICE_FORWARDED.to_string(),
                entity_type,
                entity_id,
                world_id,
                account_id: Some(user_id),
                claimant_name: String::new(),
                claimant_contact: input.contact_information.clone(),
                copyrighted_work_description: String::new(),
                infringing_material_location: String::new(),
                good_faith_statement: true,
                accuracy_statement: true,
                signature: String::new(),
                validity_result: None,
                missing_elements: None,
                counter_notice_id: Some(case_id),
                restoration_due_at: Some(restoration_due_at),
                created_by: Some(user_id),
            },
        )
        .await
        .map_err(|e| e.to_string())?;

        // Spec 039 FR-023d: the copies are forwarded with the same date,
        // so they come back when the source does — through the lazy
        // restoration that already exists, without an adopter asking.
        crate::moderation::reach::fan_out_forward(conn, case_id, restoration_due_at).await?;

        load_case_events(conn, case_id)
            .await
            .map_err(|e| e.to_string())
    }
    .await
    .map_err(|e: String| Error::new(e))?;

    to_graphql_case(events)
}

/// Testable core of `ModerationMutation::resolve_moderation_case`.
/// Compliance-staff-only (`is_admin`) — manually resolves a case outside
/// the automatic restoration-timer path (e.g. claimant filed further
/// legal action before the waiting period elapsed).
pub async fn resolve_moderation_case_impl(
    state: &AppState,
    is_admin: bool,
    case_id: Uuid,
    resolution: ModerationActionType,
) -> GraphQLResult<GraphQLModerationCase> {
    if !is_admin {
        return Err(Error::new(
            "Only compliance staff may resolve a moderation case",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let events = async {
        let conn = &mut *conn;
        let last = last_case_event(conn, case_id)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| "Case not found".to_string())?;

        // Spec 039 FR-028: a resolution that upholds a case which was not
        // already counting is a new strike, and the person is told. One
        // that re-affirms a case already counting is not news.
        // A copy is disabled by its source's takedown and never by hand:
        // an administrator keeps it dark or restores it through the
        // notice's case, which reaches every copy at once.
        if resolution == ModerationActionType::ContentDisabledAsCopy {
            return Err("A copy is disabled only by its source's takedown. \
                 Resolve the notice's case instead."
                .to_string());
        }

        let becomes_strike = !crate::moderation::counts_as_strike(&last.action_type)
            && crate::moderation::counts_as_strike(resolution.as_db_str());
        let owner = last.account_id;
        let resolved_type = last.entity_type.clone();
        let resolved_id = last.entity_id;

        insert_event(
            conn,
            NewContentModerationAction {
                case_id,
                action_type: resolution.as_db_str().to_string(),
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
            },
        )
        .await
        .map_err(|e| e.to_string())?;

        if becomes_strike && let Some(owner) = owner {
            crate::moderation::standing::tell_of_strike(
                conn,
                owner,
                case_id,
                crate::moderation::standing::Ladder::from_env(),
            )
            .await
            .map_err(|e| e.to_string())?;
        }

        // Spec 039 FR-023d: the resolution reaches the copies — restored
        // with the source or kept dark with it, never the source alone.
        crate::moderation::reach::fan_out_resolve(conn, case_id, resolution.as_db_str()).await?;

        // A copy's own case resolved directly: its adopter hears it is
        // back. Any other case returns quietly.
        if resolution == ModerationActionType::ContentRestored {
            crate::moderation::reach::tell_of_restoration(
                conn,
                case_id,
                &resolved_type,
                resolved_id,
            )
            .await
            .map_err(|e| e.to_string())?;
        }

        load_case_events(conn, case_id)
            .await
            .map_err(|e| e.to_string())
    }
    .await
    .map_err(|e: String| Error::new(e))?;

    to_graphql_case(events)
}

#[derive(Default)]
pub struct ModerationMutation;

#[async_graphql::Object]
impl ModerationMutation {
    async fn submit_takedown_notice(
        &self,
        ctx: &Context<'_>,
        input: SubmitTakedownNoticeInput,
    ) -> GraphQLResult<GraphQLModerationCase> {
        let state = app_state(ctx)?;
        submit_takedown_notice_impl(state, input).await
    }

    async fn submit_counter_notice(
        &self,
        ctx: &Context<'_>,
        input: SubmitCounterNoticeInput,
    ) -> GraphQLResult<GraphQLModerationCase> {
        let state = app_state(ctx)?;
        // Spec 039 (decided 2026-09-10): on the disabled-account allowlist. A
        // counter-notice is the statutory route back, and the account the
        // notices disabled is exactly the one that most needs it. The impl
        // still admits only the content's own GM.
        let auth_user = crate::graphql::helpers::authenticated_user_even_if_disabled(ctx)?;
        let filed =
            submit_counter_notice_impl(state, auth_user.user_id, auth_user.is_admin, input).await?;

        // A case under counter-notice review stops counting, so an account at
        // the threshold may now be below it. Swept now rather than at the
        // tick, so the person is restored when they file, not five minutes
        // later. The counter-notice is already recorded; a sweep that fails
        // is the backstop's to retry, not a reason to report failure.
        if let Err(e) =
            crate::moderation::standing::run_due_standing_work_for(state, auth_user.user_id).await
        {
            tracing::warn!("standing sweep after a counter-notice failed: {e}");
        }
        Ok(filed)
    }

    async fn resolve_moderation_case(
        &self,
        ctx: &Context<'_>,
        case_id: Uuid,
        resolution: ModerationActionType,
    ) -> GraphQLResult<GraphQLModerationCase> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        resolve_moderation_case_impl(state, auth_user.is_admin, case_id, resolution).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
    use crate::test_support::test_app_state;

    fn valid_notice_input(
        entity_type: ModerationEntityType,
        entity_id: Uuid,
    ) -> SubmitTakedownNoticeInput {
        SubmitTakedownNoticeInput {
            entity_type,
            entity_id,
            claimant_name: "Acme Corp".to_string(),
            claimant_contact: "legal@acme.example".to_string(),
            copyrighted_work_description: "Acme Sourcebook Vol. 1".to_string(),
            infringing_material_location: entity_id.to_string(),
            good_faith_statement: true,
            accuracy_statement: true,
            signature: "Jane Claimant".to_string(),
        }
    }

    /// **FR-040d, and the one that matters most in this file.**
    ///
    /// A takedown is a legal obligation with a committed response window. The
    /// mirror hook that runs after it talks to a repository the platform does
    /// not control — a host that is down, a grant that was revoked, a
    /// repository that was deleted. None of that may reverse or block the
    /// disabling, and the structural guarantee is that the hook returns a
    /// report rather than a Result. This is the test that the guarantee holds
    /// in the path that actually runs.
    ///
    /// The connection here points at a repository that cannot resolve, so the
    /// hook genuinely fails rather than being skipped.
    #[tokio::test]
    async fn a_takedown_succeeds_even_when_the_worlds_mirror_cannot_be_reached() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let entry_id = crate::test_support::pg::insert_test_lore_entry(&mut db, world_id, owner_id);

        let now = chrono::Utc::now().naive_utc();
        // Not a number, so the withdrawal fails while parsing the
        // installation reference — before any HTTP. The test then
        // needs no network and fails the same way on every machine,
        // where an unreachable *host* would make it depend on whether
        // this one is online.
        //
        // The repository is unique per run: FR-033's constraint is
        // instance-wide, so a fixed name here makes the second run of this
        // test fail on the previous run's row rather than on anything it
        // asserts. And public, so the hook tries to lodge and fails against
        // a repository that does not exist — the failure is real rather
        // than short-circuited by the private skip.
        sqlx::query!(
            "INSERT INTO lore_repository_connections
                 (id, world_id, host_kind, installation_ref, repository_ref, branch,
                  directory, incoming_enabled, notice_acknowledged_at, state, state_reason,
                  repository_is_public, visibility_checked_at, deactivated_at,
                  deactivated_reason, last_synced_at, last_written_commit,
                  created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, 'test', 'not-an-installation', $3, 'main', 'lore', false, $4,
                     'working', NULL, true, $4, NULL, NULL, NULL, NULL, $5, $5, $4, $4)",
            Uuid::now_v7(),
            world_id,
            format!("no-such-owner/no-such-repository-{}", Uuid::now_v7()),
            now,
            owner_id,
        )
        .execute(&state.pg)
        .await
        .unwrap();

        let case = submit_takedown_notice_impl(
            &state,
            valid_notice_input(ModerationEntityType::WorldLoreEntry, entry_id),
        )
        .await
        .expect("a takedown must not fail because a repository is unreachable");

        assert!(
            case.events
                .iter()
                .any(|e| matches!(e.action_type, ModerationActionType::ContentDisabled)),
            "the content was not disabled",
        );

        // And the obligation was recorded as unmet rather than silently
        // dropped — FR-040d requires an administrator to be able to find it.
        // `lore_sync::disassociate::failed_notices`'s question.
        let unmet = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM lore_disassociation_notices
               WHERE outcome = 'failed'"#
        )
        .fetch_one(&state.pg)
        .await
        .expect("the failed notices are queryable");
        assert!(
            unmet > 0,
            "a failed withdrawal left no record for an administrator",
        );
    }

    #[tokio::test]
    async fn valid_notice_disables_the_target_actor() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = crate::test_support::pg::insert_test_scene(&mut db, world_id, owner_id);
        let actor_id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_actors
                 (origin, id, world_id, scene_id, actor_type, game_system_id, label,
                  created_by, owned_by, is_public, is_npc, created_at, updated_at)
             VALUES ($1, $2, $3, $4, 'npc', 'dnd5e', 'Infringing NPC', $5, $5, false, true,
                     $6, $6)",
            crate::compendium::origin::ContentOrigin::Authored
                as crate::compendium::origin::ContentOrigin,
            actor_id,
            world_id,
            scene_id,
            owner_id,
            now,
        )
        .execute(&state.pg)
        .await
        .unwrap();

        let case = submit_takedown_notice_impl(
            &state,
            valid_notice_input(ModerationEntityType::WorldActor, actor_id),
        )
        .await
        .expect("valid notice should succeed");

        assert_eq!(case.current_status, ModerationActionType::ContentDisabled);

        let status = crate::moderation::effective_status(&state, "world_actor", actor_id)
            .await
            .expect("status query should not error");
        assert_eq!(
            status.as_deref(),
            Some(crate::moderation::action_type::CONTENT_DISABLED)
        );
    }

    #[tokio::test]
    async fn incomplete_notice_is_rejected_without_disabling_content() {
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
                name: "Totally Original Sword".to_string(),
                description: None,
            },
        )
        .await
        .expect("item creation should succeed")
        .id;

        let mut input = valid_notice_input(ModerationEntityType::WorldItem, item_id);
        input.accuracy_statement = false;

        let case = submit_takedown_notice_impl(&state, input)
            .await
            .expect("incomplete notice should still be logged, not error");
        assert_eq!(
            case.current_status,
            ModerationActionType::NoticeRejectedIncomplete
        );

        let status = crate::moderation::effective_status(&state, "world_item", item_id)
            .await
            .expect("status query should not error");
        assert!(
            status.is_none(),
            "an incomplete notice must not disable the entity"
        );
    }

    fn valid_counter_notice_input(case_id: Uuid) -> SubmitCounterNoticeInput {
        SubmitCounterNoticeInput {
            case_id,
            removed_material_description: "My homebrew NPC, entirely SRD-derived".to_string(),
            good_faith_mistake_statement: true,
            consent_to_jurisdiction: true,
            contact_information: "gm@example.com".to_string(),
            signature: "GM Name".to_string(),
        }
    }

    /// US2: only the content's owning GM may submit a counter-notice, and
    /// doing so forwards the case without yet restoring it.
    #[tokio::test]
    async fn counter_notice_requires_owner_and_forwards_without_restoring() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let outsider_id = insert_test_user(&mut db);

        let item = crate::graphql::mutations_items::create_item_impl(
            &state,
            owner_id,
            false,
            crate::graphql::mutations_items::CreateItemInput {
                world_id,
                name: "Disputed Item".to_string(),
                description: None,
            },
        )
        .await
        .unwrap();

        let case = submit_takedown_notice_impl(
            &state,
            valid_notice_input(ModerationEntityType::WorldItem, item.id),
        )
        .await
        .unwrap();

        let denied = submit_counter_notice_impl(
            &state,
            outsider_id,
            false,
            valid_counter_notice_input(case.case_id),
        )
        .await;
        assert!(
            denied.is_err(),
            "a non-owner must not be able to counter-notice"
        );

        let forwarded = submit_counter_notice_impl(
            &state,
            owner_id,
            false,
            valid_counter_notice_input(case.case_id),
        )
        .await
        .expect("owner should be able to counter-notice");
        assert_eq!(
            forwarded.current_status,
            ModerationActionType::CounterNoticeForwarded
        );

        // Not yet restored — waiting period hasn't elapsed.
        let status = crate::moderation::effective_status(&state, "world_item", item.id)
            .await
            .unwrap();
        assert_eq!(
            status.as_deref(),
            Some(crate::moderation::action_type::CONTENT_DISABLED)
        );
    }

    /// US2 Scenario 4: compliance staff can block restoration before the
    /// waiting period elapses.
    #[tokio::test]
    async fn staff_can_block_restoration_before_waiting_period_elapses() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        let item = crate::graphql::mutations_items::create_item_impl(
            &state,
            owner_id,
            false,
            crate::graphql::mutations_items::CreateItemInput {
                world_id,
                name: "Disputed Item 2".to_string(),
                description: None,
            },
        )
        .await
        .unwrap();

        let case = submit_takedown_notice_impl(
            &state,
            valid_notice_input(ModerationEntityType::WorldItem, item.id),
        )
        .await
        .unwrap();

        submit_counter_notice_impl(
            &state,
            owner_id,
            false,
            valid_counter_notice_input(case.case_id),
        )
        .await
        .unwrap();

        let denied_for_player = resolve_moderation_case_impl(
            &state,
            false,
            case.case_id,
            ModerationActionType::ContentRemainsDisabled,
        )
        .await;
        assert!(
            denied_for_player.is_err(),
            "a non-admin must not resolve a case"
        );

        let resolved = resolve_moderation_case_impl(
            &state,
            true,
            case.case_id,
            ModerationActionType::ContentRemainsDisabled,
        )
        .await
        .expect("compliance staff should be able to resolve the case");
        assert_eq!(
            resolved.current_status,
            ModerationActionType::ContentRemainsDisabled
        );

        let status = crate::moderation::effective_status(&state, "world_item", item.id)
            .await
            .unwrap();
        assert_eq!(
            status.as_deref(),
            Some(crate::moderation::action_type::CONTENT_REMAINS_DISABLED)
        );
    }
}
