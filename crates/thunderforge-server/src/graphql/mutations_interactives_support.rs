//! What the interactive mutations are built out of.
//!
//! Split out of `mutations_interactives.rs` so the `#[Object]` impl and the
//! rule it enforces stay readable on their own. Everything here is below that
//! decision, not part of it: taking a `once` firing without racing, turning
//! stored rows into drafts and back, describing validation failures, and
//! announcing what happened on the world event stream.
//!
//! None of it decides whether an activation is *allowed* — that stays with
//! the caller, from stored state, per the parent module's header.

use async_graphql::{Error, Json, Result as GraphQLResult};
use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

use thunderforge_canvas_core::interaction::{
    Activation, ActivationOutcome, FireMode, InteractiveDraft, RegionGeometry, SubjectKind, Trigger,
};

use super::{
    GraphQLActivationResult, GraphQLCreateInteractiveInput, GraphQLUpdateInteractiveInput,
};
use crate::play_pause::gate::{refusal_or_pg, refuse_scene_if_paused_pg};
use crate::world_events::{
    EVENT_CODE_INTERACTION_REQUEST, EVENT_CODE_INTERACTIVE_CHANGED, EVENT_CODE_WALL_CHANGED,
    record_world_event_pg, world_id_for_scene_pg,
};

/// Take the one firing a `once` interactive has, if it is still there.
///
/// A conditional update rather than a read-then-write: the read has already
/// happened, and between it and here another request may have fired the same
/// interactive. `WHERE fired_at IS NULL` makes the database the arbiter, which
/// is the only party both requests agree on.
pub(super) async fn claim_firing(
    conn: &mut PgConnection,
    interactive_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let now = Utc::now().naive_utc();
    let claimed = sqlx::query!(
        "UPDATE interactives SET fired_at = $2, updated_by = $3, updated_at = $2
         WHERE interactive_id = $1 AND fired_at IS NULL",
        interactive_id,
        now,
        user_id,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(claimed > 0)
}

pub(super) async fn announce(
    conn: &mut PgConnection,
    scene_id: Uuid,
    action: &str,
    id: Uuid,
    user_id: Uuid,
) {
    if let Ok(world_id) = world_id_for_scene_pg(conn, scene_id).await {
        let _ = record_world_event_pg(
            conn,
            world_id,
            EVENT_CODE_INTERACTIVE_CHANGED,
            Some(serde_json::json!({
                "action": action,
                "interactive_id": id,
                "scene_id": scene_id,
            })),
            user_id,
        )
        .await;
    }
}

pub(super) fn gm_view(
    row: crate::models::Interactive,
) -> crate::graphql::queries::interactives::GraphQLInteractive {
    let available = crate::interaction::is_available(row.effect_id.as_deref());
    crate::graphql::queries::interactives::GraphQLInteractive {
        interactive_id: row.interactive_id,
        scene_id: row.scene_id,
        level_id: row.level_id,
        subject_kind: row.subject_kind,
        subject_ref: row.subject_ref,
        geometry: row.geometry.map(Json),
        trigger: row.trigger,
        effect_id: row.effect_id,
        effect_config: row.effect_config.map(Json),
        activation: Some(row.activation),
        fire_mode: Some(row.fire_mode),
        fired_at: row.fired_at,
        available: Some(available),
        can_activate: true,
    }
}

pub(super) fn describe(errors: &[thunderforge_canvas_core::interaction::AuthoringError]) -> String {
    errors
        .iter()
        .map(|e| e.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn parse_geometry(value: &Option<serde_json::Value>) -> Option<RegionGeometry> {
    value
        .as_ref()
        .and_then(|v| serde_json::from_value::<RegionGeometry>(v.clone()).ok())
}

pub(super) fn draft_from_create(
    input: &GraphQLCreateInteractiveInput,
) -> GraphQLResult<InteractiveDraft> {
    Ok(InteractiveDraft {
        subject_kind: SubjectKind::from_str_loose(&input.subject_kind)
            .ok_or_else(|| Error::new("subjectKind must be prop, door or region"))?,
        subject_ref: input.subject_ref.map(|id| id.to_string()),
        geometry: parse_geometry(&input.geometry.as_ref().map(|j| j.0.clone())),
        effect_id: input.effect_id.clone(),
        effect_config: input
            .effect_config
            .as_ref()
            .map(|j| j.0.clone())
            .unwrap_or(serde_json::Value::Null),
        trigger: Trigger::from_str_loose(&input.trigger)
            .ok_or_else(|| Error::new("trigger must be click or enter"))?,
        activation: Activation::from_str_loose(&input.activation)
            .ok_or_else(|| Error::new("activation must be anyone, gm_only or requires_approval"))?,
        fire_mode: input
            .fire_mode
            .as_deref()
            .and_then(FireMode::from_str_loose)
            .unwrap_or_default(),
    })
}

/// A stored or merged row that does not read as a draft: the caller's
/// generic refusal, as the old driver's rollback marker was before spec 109.
pub(super) fn unreadable_draft() -> sqlx::Error {
    sqlx::Error::Protocol(String::from(
        "the interactive does not read as a valid draft",
    ))
}

pub(super) fn draft_from_row(
    row: &crate::models::Interactive,
) -> Result<InteractiveDraft, sqlx::Error> {
    Ok(InteractiveDraft {
        subject_kind: SubjectKind::from_str_loose(&row.subject_kind)
            .ok_or_else(unreadable_draft)?,
        subject_ref: row.subject_ref.map(|id| id.to_string()),
        geometry: parse_geometry(&row.geometry),
        effect_id: row.effect_id.clone(),
        effect_config: row.effect_config.clone().unwrap_or(serde_json::Value::Null),
        trigger: Trigger::from_str_loose(&row.trigger).ok_or_else(unreadable_draft)?,
        activation: Activation::from_str_loose(&row.activation).ok_or_else(unreadable_draft)?,
        fire_mode: FireMode::from_str_loose(&row.fire_mode).unwrap_or_default(),
    })
}

/// Apply a partial edit, so the *result* can be validated rather than the patch.
pub(super) fn merge(
    existing: &crate::models::Interactive,
    input: &GraphQLUpdateInteractiveInput,
) -> crate::models::Interactive {
    let clear = input.clear_effect.unwrap_or(false);
    crate::models::Interactive {
        geometry: input
            .geometry
            .as_ref()
            .map(|j| j.0.clone())
            .or_else(|| existing.geometry.clone()),
        effect_id: if clear {
            None
        } else {
            input
                .effect_id
                .clone()
                .or_else(|| existing.effect_id.clone())
        },
        effect_config: if clear {
            None
        } else {
            input
                .effect_config
                .as_ref()
                .map(|j| j.0.clone())
                .or_else(|| existing.effect_config.clone())
        },
        trigger: input
            .trigger
            .clone()
            .unwrap_or_else(|| existing.trigger.clone()),
        activation: input
            .activation
            .clone()
            .unwrap_or_else(|| existing.activation.clone()),
        fire_mode: input
            .fire_mode
            .clone()
            .unwrap_or_else(|| existing.fire_mode.clone()),
        ..existing.clone()
    }
}

/// Approve or refuse one pending request.
///
/// # Why permission is re-checked here rather than trusted from the request
///
/// A request records that somebody *asked*. It does not record that they were
/// allowed, and it must not: minutes may pass between the asking and the
/// deciding, and a Game Master who locks a door and then approves a queued
/// request to open it has contradicted themselves. The lock wins, because it
/// is the more recent statement of what they want.
///
/// So approval re-runs the same resolution an activation runs, against the
/// world as it is now. The requester is the actor, not the Game Master —
/// otherwise approving would silently grant the requester the GM's
/// permissions, which is the one thing an approval flow must never do.
pub(crate) async fn decide_request_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    request_id: Uuid,
    approve: bool,
) -> GraphQLResult<GraphQLActivationResult> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let conn = &mut *conn;

    let request = sqlx::query!(
        "SELECT interactive_id, scene_id, requested_by, state FROM interaction_requests
         WHERE request_id = $1 LIMIT 1",
        request_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Request not found"))?;
    let (interactive_id, scene_id, requested_by, current_state) = (
        request.interactive_id,
        request.scene_id,
        request.requested_by,
        request.state,
    );

    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, scene_id)
        .await
        .map_err(|_| Error::new("Failed to check permission"))?
    {
        return Err(Error::new("Only the Game Master decides a request"));
    }
    refuse_scene_if_paused_pg(conn, scene_id).await?;

    // The requester does not decide their own request, even when the
    // requester runs the world — a Game Master's own activation never
    // queues in the first place, so a GM deciding one of their own means
    // something has gone wrong upstream.
    if requested_by == user_id {
        return Err(Error::new("A request is not decided by whoever raised it"));
    }

    if current_state != crate::interaction::REQUEST_PENDING {
        return Err(Error::new("That request has already been decided"));
    }

    let world_id = world_id_for_scene_pg(conn, scene_id).await?;

    if !approve {
        crate::interaction::decide(
            conn,
            request_id,
            crate::interaction::REQUEST_REFUSED,
            user_id,
        )
        .await
        .map_err(|e| Error::new(format!("Failed to refuse: {e}")))?;
        announce_request(conn, world_id, scene_id, request_id, "refused", user_id).await;
        return Ok(GraphQLActivationResult::from_outcome(
            thunderforge_canvas_core::interaction::ActivationOutcome::Refused {
                reason: thunderforge_canvas_core::interaction::RefusalReason::GmOnly,
            },
        ));
    }

    // Re-resolve against the world as it is now, as the *requester*.
    let loaded = crate::interaction::load(conn, interactive_id)
        .await
        .map_err(|_| Error::new("The interactive is gone"))?;
    let requester_is_gm = crate::world::twins::actor_in_world(conn, requested_by, false, world_id)
        .await
        .runs_the_world();

    // Approval is the permission being granted, so the approval mode
    // itself no longer applies — anything *else* that would refuse it
    // still does.
    let mut context = loaded.context(requester_is_gm);
    if context.activation == Activation::RequiresApproval {
        context.activation = Activation::Anyone;
    }
    let outcome = thunderforge_canvas_core::interaction::resolve_activation(context);
    let mut result = GraphQLActivationResult::from_outcome(outcome);

    // Decided either way: a request the GM acted on does not stay pending
    // because the world moved underneath it. They answered.
    crate::interaction::decide(
        conn,
        request_id,
        crate::interaction::REQUEST_APPROVED,
        user_id,
    )
    .await
    .map_err(|e| Error::new(format!("Failed to approve: {e}")))?;

    if outcome == ActivationOutcome::Performed {
        if loaded.fire_mode() == FireMode::Once
            && !claim_firing(conn, interactive_id, requested_by).await?
        {
            result = GraphQLActivationResult::from_outcome(ActivationOutcome::Refused {
                reason: thunderforge_canvas_core::interaction::RefusalReason::AlreadyFired,
            });
        } else {
            result.effect_id = loaded.row.effect_id.clone();
            result.effect_config = loaded.row.effect_config.clone().map(Json);
            if let Some(effect_id) = &loaded.row.effect_id {
                let performed = crate::interaction::perform(
                    conn,
                    effect_id,
                    loaded
                        .row
                        .effect_config
                        .as_ref()
                        .unwrap_or(&serde_json::Value::Null),
                    loaded.row.scene_id,
                )
                .await
                .map_err(|e| Error::new(format!("Failed to perform effect: {e}")))?;
                result.notices = performed.notices.clone();
                // Scene levels: an approved way between floors moves the
                // token that asked. One that has since been deleted has
                // nowhere to be moved from, and the approval stands.
                if crate::level_travel::is_travel(&loaded.row)
                    && let Some(token_id) =
                        crate::level_travel::traveller_of_request(conn, request_id)
                            .await
                            .map_err(|_| Error::new("Failed to perform effect"))?
                {
                    crate::level_travel::travel(conn, token_id, &loaded.row, user_id)
                        .await
                        .map_err(|e| Error::new(e.to_string()))?;
                }
                if let Some(subject) = performed.door {
                    // Through the one announcer, so an opened door reaches
                    // every board the same way a designated one does.
                    announce_door(conn, scene_id, subject, user_id).await;
                }
                if performed.lights_changed {
                    let _ = record_world_event_pg(
                        conn,
                        world_id,
                        crate::world_events::EVENT_CODE_LIGHT_SOURCE_CHANGED,
                        Some(serde_json::json!({
                            "action": "updated",
                            "scene_id": scene_id,
                        })),
                        user_id,
                    )
                    .await;
                }
            }
        }
    }

    announce_request(conn, world_id, scene_id, request_id, "approved", user_id).await;
    Ok(result)
}

pub(super) async fn announce_request(
    conn: &mut PgConnection,
    world_id: Uuid,
    scene_id: Uuid,
    request_id: Uuid,
    action: &str,
    user_id: Uuid,
) {
    let _ = record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_INTERACTION_REQUEST,
        Some(serde_json::json!({
            "action": action,
            "request_id": request_id,
            "scene_id": scene_id,
        })),
        user_id,
    )
    .await;
}

/// Which door property a GM-only mutation is setting.
///
/// One function for both, because the authorization, the announcement and the
/// shape are identical and two copies would be two things to keep right.
#[derive(Debug, Clone, Copy)]
pub(crate) enum DoorFlag {
    Locked(bool),
    Secret(bool),
}

pub(crate) async fn set_door_flag_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    wall_id: Uuid,
    flag: DoorFlag,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    set_door_flag(&mut conn, user_id, is_admin, wall_id, flag)
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to change the door (not found or not yours)"))
}

async fn set_door_flag(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    wall_id: Uuid,
    flag: DoorFlag,
) -> Result<bool, sqlx::Error> {
    let scene_id = sqlx::query_scalar!(
        "SELECT scene_id FROM walls WHERE wall_id = $1 LIMIT 1",
        wall_id
    )
    .fetch_one(&mut *conn)
    .await?;

    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
        return Err(sqlx::Error::RowNotFound);
    }
    refuse_scene_if_paused_pg(conn, scene_id).await?;

    let now = Utc::now().naive_utc();
    match flag {
        DoorFlag::Locked(locked) => {
            sqlx::query!(
                "UPDATE walls SET locked = $2, updated_by = $3, updated_at = $4
                 WHERE wall_id = $1",
                wall_id,
                locked,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?;
        }
        DoorFlag::Secret(secret) => {
            sqlx::query!(
                "UPDATE walls SET secret = $2, updated_by = $3, updated_at = $4
                 WHERE wall_id = $1",
                wall_id,
                secret,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?;
        }
    }

    announce_door(conn, scene_id, wall_id, user_id).await;
    Ok(true)
}

pub(crate) async fn set_door_designation_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    wall_id: Uuid,
    is_door: bool,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    set_door_designation(&mut conn, user_id, is_admin, wall_id, is_door)
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to designate the door (not found or not yours)"))
}

async fn set_door_designation(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    wall_id: Uuid,
    is_door: bool,
) -> Result<bool, sqlx::Error> {
    use thunderforge_canvas_core::wall::{DoorState, SET_STATE, STATE_KEY, TARGET_KEY};

    let scene_id = sqlx::query_scalar!(
        "SELECT scene_id FROM walls WHERE wall_id = $1 LIMIT 1",
        wall_id
    )
    .fetch_one(&mut *conn)
    .await?;

    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
        return Err(sqlx::Error::RowNotFound);
    }
    refuse_scene_if_paused_pg(conn, scene_id).await?;

    let now = Utc::now().naive_utc();
    // A newly designated door starts closed, because a door drawn on a map
    // is a door in a wall — a wall that turned into a hole the moment it
    // became a door would change what the room does.
    let next = if is_door {
        DoorState::Closed
    } else {
        DoorState::None
    };
    sqlx::query!(
        "UPDATE walls SET door_state = $2, updated_by = $3, updated_at = $4 WHERE wall_id = $1",
        wall_id,
        next.as_str(),
        user_id,
        now,
    )
    .execute(&mut *conn)
    .await?;

    if is_door {
        let already = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM interactives WHERE subject_ref = $1"#,
            wall_id
        )
        .fetch_one(&mut *conn)
        .await?;
        if already == 0 {
            // Toggle, targeting itself: clicking the door does what a
            // person at a door does.
            let config = serde_json::json!({
                TARGET_KEY: wall_id.to_string(),
                STATE_KEY: "toggle",
            });
            sqlx::query!(
                "INSERT INTO interactives
                     (interactive_id, scene_id, subject_kind, subject_ref, effect_id,
                      effect_config, trigger, activation, fire_mode, created_by, updated_by,
                      created_at, updated_at)
                 VALUES ($1, $2, 'door', $3, $4, $5, 'click', 'anyone', 'always', $6, $6, $7, $7)",
                Uuid::now_v7(),
                scene_id,
                wall_id,
                SET_STATE,
                config,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await?;
        }
    } else {
        // Undesignating removes what the designation created. A door on a
        // wall that is no longer a door is not a thing.
        sqlx::query!("DELETE FROM interactives WHERE subject_ref = $1", wall_id)
            .execute(&mut *conn)
            .await?;
    }

    announce_door(conn, scene_id, wall_id, user_id).await;
    Ok(true)
}

/// Announce a door change — as a door, and as the wall change it also is.
///
/// # Why both
///
/// A door lives on a `walls` row: designating one, opening one, locking one
/// and revealing one all change that row. Clients re-read a scene's walls when
/// they are told a *wall* changed (code 10); nothing re-reads them on a door
/// change (code 21), which only refreshes the interactive markers.
///
/// So announcing a door alone left every other board holding the wall as it
/// was: a door opened by one person stayed shut for the Game Master and for
/// every other player until they reloaded — for passage, for sight and for
/// light alike, since all three read the same walls. Worse, a wall that had
/// just *become* a door was still a plain wall elsewhere, so the opener's own
/// client had no door to open and its optimistic path did nothing.
///
/// The playtest of 2026-09-11 recorded all of that (spec 045). Both events are
/// recorded because both are true, and because the wall one is what carries
/// the change to the people looking at it.
pub(super) async fn announce_door(
    conn: &mut PgConnection,
    scene_id: Uuid,
    wall_id: Uuid,
    user_id: Uuid,
) {
    if let Ok(world_id) = world_id_for_scene_pg(conn, scene_id).await {
        let _ = record_world_event_pg(
            conn,
            world_id,
            crate::world_events::EVENT_CODE_DOOR_CHANGED,
            Some(serde_json::json!({
                "action": "changed",
                "wall_id": wall_id,
                "scene_id": scene_id,
            })),
            user_id,
        )
        .await;
        let _ = record_world_event_pg(
            conn,
            world_id,
            EVENT_CODE_WALL_CHANGED,
            Some(serde_json::json!({
                "action": "updated",
                "wall_id": wall_id,
                "scene_id": scene_id,
            })),
            user_id,
        )
        .await;
    }
}
