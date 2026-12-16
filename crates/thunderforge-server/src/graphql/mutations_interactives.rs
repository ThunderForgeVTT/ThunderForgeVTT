//! Authoring, activation and approval for interactive elements (spec 030).
//!
//! # The rule this file exists to get right
//!
//! *A player cannot open a locked door.* The tempting implementation is to not
//! draw the button, which passes every test that looks at a screen and fails
//! the moment somebody calls the mutation directly. Principle III puts
//! authorization at the data boundary, and this is the boundary.
//!
//! So every refusal below is decided here, from stored state, by
//! `canvas-core`'s activation table — not inferred from what a client chose to
//! offer. The engine may apply the visible change optimistically for
//! responsiveness; it is never a second authority on whether the change was
//! allowed.

use async_graphql::{Context, Error, InputObject, Json, Result as GraphQLResult, SimpleObject};
use chrono::Utc;
use uuid::Uuid;

use thunderforge_canvas_core::interaction::{ActivationOutcome, FireMode, validate_draft};

use crate::graphql::{app_state, authenticated_user};
use crate::play_pause::gate::{refusal_or_pg, refuse_if_paused_pg, refuse_scene_if_paused_pg};
use crate::world_events::{
    EVENT_CODE_INTERACTION_REQUEST, EVENT_CODE_INTERACTIVE_CHANGED, record_world_event_pg,
    world_id_for_scene_pg,
};

#[derive(InputObject, Debug, Clone)]
pub struct GraphQLCreateInteractiveInput {
    pub scene_id: Uuid,
    /// Which level it goes on. Omitted: its subject's level, and for a
    /// region the scene's entry level.
    pub level_id: Option<Uuid>,
    /// `prop`, `door` or `region`.
    pub subject_kind: String,
    /// The token for a prop, the wall for a door. Omitted for a region.
    pub subject_ref: Option<Uuid>,
    /// The area, for a region. Omitted otherwise.
    pub geometry: Option<Json<serde_json::Value>>,
    /// Omitted for scenery, which is legitimate.
    pub effect_id: Option<String>,
    pub effect_config: Option<Json<serde_json::Value>>,
    /// `click` or `enter`.
    pub trigger: String,
    /// `anyone`, `gm_only` or `requires_approval`.
    pub activation: String,
    /// `always` or `once`.
    pub fire_mode: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateInteractiveInput {
    pub geometry: Option<Json<serde_json::Value>>,
    pub effect_id: Option<String>,
    pub effect_config: Option<Json<serde_json::Value>>,
    pub trigger: Option<String>,
    pub activation: Option<String>,
    pub fire_mode: Option<String>,
    /// Explicitly clear the effect, turning an interactive back into scenery.
    ///
    /// Needed because an absent `effectId` means "leave it alone" in a partial
    /// update, and there would otherwise be no way to say "remove it".
    pub clear_effect: Option<bool>,
}

/// What happened, as a tagged outcome rather than a boolean.
///
/// "It did not run" covers four genuinely different situations, and a player
/// told only "no" cannot tell a locked door from a broken product.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLActivationResult {
    /// `performed`, `requested`, `refused`, `unavailable` or `noEffect`.
    pub outcome: String,
    /// `gmOnly`, `locked` or `alreadyFired`. Present only when refused.
    pub reason: Option<String>,
    /// Present only when a request was raised.
    pub request_id: Option<Uuid>,
    /// The effect to run and its configuration, for the client to apply
    /// optimistically. Present only when the effect actually ran.
    pub effect_id: Option<String>,
    pub effect_config: Option<Json<serde_json::Value>>,
    /// Things the Game Master should know about what just ran.
    ///
    /// Empty for a player, always. These are notes about the *authoring* — a
    /// switch naming a lamp that has been deleted — and a player has no use
    /// for one and no way to act on it.
    pub notices: Vec<String>,
}

impl GraphQLActivationResult {
    fn from_outcome(outcome: ActivationOutcome) -> Self {
        let (name, reason) = match outcome {
            ActivationOutcome::Performed => ("performed", None),
            ActivationOutcome::Requested => ("requested", None),
            ActivationOutcome::Refused { reason } => ("refused", Some(reason.as_str().to_string())),
            ActivationOutcome::Unavailable => ("unavailable", None),
            ActivationOutcome::NoEffect => ("noEffect", None),
        };
        Self {
            outcome: name.to_string(),
            reason,
            request_id: None,
            effect_id: None,
            effect_config: None,
            notices: Vec::new(),
        }
    }
}

#[derive(Default)]
pub struct InteractiveMutation;

/// The resolvers are deliberately thin.
///
/// Each one reads the caller out of the GraphQL context and hands off to an
/// `_impl` free function below. That is not ceremony: `Context<'_>` cannot be
/// constructed in a test, so a rule living inside a resolver can only ever be
/// tested through a running server. The rules here — a player cannot author,
/// a player cannot open a locked door — are exactly the ones that must be
/// provable at the server rather than through a screen.
#[async_graphql::Object]
impl InteractiveMutation {
    /// Author an interactive. Game Master only (FR-005).
    async fn create_interactive(
        &self,
        ctx: &Context<'_>,
        input: GraphQLCreateInteractiveInput,
    ) -> GraphQLResult<super::queries::interactives::GraphQLInteractive> {
        let auth_user = authenticated_user(ctx)?;
        create_interactive_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            input,
        )
        .await
    }

    /// Edit an interactive. Game Master only.
    async fn update_interactive(
        &self,
        ctx: &Context<'_>,
        interactive_id: Uuid,
        input: GraphQLUpdateInteractiveInput,
    ) -> GraphQLResult<super::queries::interactives::GraphQLInteractive> {
        let auth_user = authenticated_user(ctx)?;
        update_interactive_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            interactive_id,
            input,
        )
        .await
    }

    /// Remove an interactive. Game Master only.
    async fn delete_interactive(
        &self,
        ctx: &Context<'_>,
        interactive_id: Uuid,
    ) -> GraphQLResult<bool> {
        let auth_user = authenticated_user(ctx)?;
        delete_interactive_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            interactive_id,
        )
        .await
    }

    /// Let a `once` interactive fire again (FR-031). Game Master only.
    async fn reset_interactive(
        &self,
        ctx: &Context<'_>,
        interactive_id: Uuid,
    ) -> GraphQLResult<super::queries::interactives::GraphQLInteractive> {
        let auth_user = authenticated_user(ctx)?;
        reset_interactive_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            interactive_id,
        )
        .await
    }

    /// Run a request the Game Master has approved.
    ///
    /// The effect runs **now**, with the permission it has **now** — not the
    /// permission it had when the player asked. A GM who locked the door after
    /// the request was raised has contradicted themselves, and the lock wins.
    async fn approve_request(
        &self,
        ctx: &Context<'_>,
        request_id: Uuid,
    ) -> GraphQLResult<GraphQLActivationResult> {
        let auth_user = authenticated_user(ctx)?;
        decide_request_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            request_id,
            true,
        )
        .await
    }

    /// Turn a request down. The requester is told (FR-028).
    async fn refuse_request(
        &self,
        ctx: &Context<'_>,
        request_id: Uuid,
    ) -> GraphQLResult<GraphQLActivationResult> {
        let auth_user = authenticated_user(ctx)?;
        decide_request_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            request_id,
            false,
        )
        .await
    }

    /// Make a wall a door, or stop it being one (FR-007). Game Master only.
    ///
    /// Designating also gives the door an interactive, so it can be opened by
    /// clicking it without the Game Master having to author one — a door
    /// nobody can touch is not what "designate a door" means to anybody.
    async fn set_door_designation(
        &self,
        ctx: &Context<'_>,
        wall_id: Uuid,
        is_door: bool,
    ) -> GraphQLResult<bool> {
        let auth_user = authenticated_user(ctx)?;
        set_door_designation_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            wall_id,
            is_door,
        )
        .await
    }

    /// Lock or unlock a door (FR-013). Game Master only.
    async fn set_door_lock(
        &self,
        ctx: &Context<'_>,
        wall_id: Uuid,
        locked: bool,
    ) -> GraphQLResult<bool> {
        let auth_user = authenticated_user(ctx)?;
        set_door_flag_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            wall_id,
            DoorFlag::Locked(locked),
        )
        .await
    }

    /// Hide or reveal a secret door. Game Master only.
    async fn set_door_secret(
        &self,
        ctx: &Context<'_>,
        wall_id: Uuid,
        secret: bool,
    ) -> GraphQLResult<bool> {
        let auth_user = authenticated_user(ctx)?;
        set_door_flag_impl(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            wall_id,
            DoorFlag::Secret(secret),
        )
        .await
    }

    /// The one mutation a player calls.
    ///
    /// Every refusal is decided at the server, from stored state. A client
    /// that draws the button anyway is told no.
    async fn activate_interactive(
        &self,
        ctx: &Context<'_>,
        interactive_id: Uuid,
        // Which token is acting. Needed by an effect that moves somebody — a
        // ladder to another level — and ignored by every other.
        token_id: Option<Uuid>,
    ) -> GraphQLResult<GraphQLActivationResult> {
        let auth_user = authenticated_user(ctx)?;
        activate_interactive_as(
            app_state(ctx)?,
            auth_user.user_id,
            auth_user.is_admin,
            interactive_id,
            token_id,
        )
        .await
    }
}

pub(crate) async fn create_interactive_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    input: GraphQLCreateInteractiveInput,
) -> GraphQLResult<super::queries::interactives::GraphQLInteractive> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let draft = draft_from_create(&input)?;
    validate_draft(&draft, crate::interaction::registry())
        .map_err(|errors| Error::new(describe(&errors)))?;

    let row = create_interactive(&mut conn, user_id, is_admin, input)
        .await
        .map_err(|e| {
            refusal_or_pg(
                e,
                "Failed to create interactive (scene not found or not yours)",
            )
        })?;

    Ok(gm_view(row))
}

async fn create_interactive(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    input: GraphQLCreateInteractiveInput,
) -> Result<crate::models::Interactive, sqlx::Error> {
    let scene_id = input.scene_id;
    let now = Utc::now().naive_utc();
    let interactive_id = Uuid::now_v7();

    // 🔐 Authoring follows the world role — the Owner and any GM,
    // never a Player.
    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
        return Err(sqlx::Error::RowNotFound);
    }
    refuse_scene_if_paused_pg(conn, scene_id).await?;

    // A level left unset (NULL) is placed by the database's insert trigger:
    // on its subject's level, or the entry level for a region.
    let row = sqlx::query_as!(
        crate::models::Interactive,
        "INSERT INTO interactives
             (interactive_id, scene_id, level_id, subject_kind, subject_ref, geometry,
              effect_id, effect_config, trigger, activation, fire_mode, created_by,
              updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12, $13, $13)
         RETURNING interactive_id, scene_id, subject_kind, subject_ref, geometry, effect_id,
                   effect_config, trigger, activation, fire_mode, fired_at, created_by,
                   updated_by, created_at, updated_at, level_id",
        interactive_id,
        scene_id,
        input.level_id,
        input.subject_kind,
        input.subject_ref,
        input.geometry.map(|j| j.0),
        input.effect_id,
        input.effect_config.map(|j| j.0),
        input.trigger,
        input.activation,
        input.fire_mode.unwrap_or_else(|| String::from("always")),
        user_id,
        now,
    )
    .fetch_one(&mut *conn)
    .await?;

    announce(conn, scene_id, "created", interactive_id, user_id).await;
    Ok(row)
}

pub(crate) async fn update_interactive_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
    input: GraphQLUpdateInteractiveInput,
) -> GraphQLResult<super::queries::interactives::GraphQLInteractive> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let row = update_interactive(&mut conn, user_id, is_admin, interactive_id, input)
        .await
        .map_err(|e| {
            refusal_or_pg(
                e,
                "Failed to update interactive (not found, not yours, or invalid)",
            )
        })?;

    Ok(gm_view(row))
}

async fn update_interactive(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
    input: GraphQLUpdateInteractiveInput,
) -> Result<crate::models::Interactive, sqlx::Error> {
    let existing = sqlx::query_as!(
        crate::models::Interactive,
        "SELECT interactive_id, scene_id, subject_kind, subject_ref, geometry, effect_id,
                effect_config, trigger, activation, fire_mode, fired_at, created_by,
                updated_by, created_at, updated_at, level_id
         FROM interactives WHERE interactive_id = $1 LIMIT 1",
        interactive_id
    )
    .fetch_one(&mut *conn)
    .await?;

    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, existing.scene_id).await? {
        return Err(sqlx::Error::RowNotFound);
    }
    refuse_scene_if_paused_pg(conn, existing.scene_id).await?;

    // Validate the *result*, not the patch. A partial edit that leaves
    // an interactive in a shape authoring would have refused is the
    // same invalid state, arrived at in two steps.
    let merged = merge(&existing, &input);
    let draft = draft_from_row(&merged)?;
    validate_draft(&draft, crate::interaction::registry()).map_err(|_| unreadable_draft())?;

    let clear = input.clear_effect.unwrap_or(false);
    let now = Utc::now().naive_utc();
    let row = sqlx::query_as!(
        crate::models::Interactive,
        "UPDATE interactives
         SET geometry = $2, effect_id = $3, effect_config = $4, trigger = $5,
             activation = $6, fire_mode = $7, updated_by = $8, updated_at = $9
         WHERE interactive_id = $1
         RETURNING interactive_id, scene_id, subject_kind, subject_ref, geometry, effect_id,
                   effect_config, trigger, activation, fire_mode, fired_at, created_by,
                   updated_by, created_at, updated_at, level_id",
        interactive_id,
        merged.geometry.clone(),
        if clear {
            None
        } else {
            merged.effect_id.clone()
        },
        if clear {
            None
        } else {
            merged.effect_config.clone()
        },
        merged.trigger.clone(),
        merged.activation.clone(),
        merged.fire_mode.clone(),
        user_id,
        now,
    )
    .fetch_one(&mut *conn)
    .await?;

    announce(conn, row.scene_id, "updated", interactive_id, user_id).await;
    Ok(row)
}

pub(crate) async fn delete_interactive_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    delete_interactive(&mut conn, user_id, is_admin, interactive_id)
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to delete interactive (not found or not yours)"))
}

async fn delete_interactive(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let scene_id = sqlx::query_scalar!(
        "SELECT scene_id FROM interactives WHERE interactive_id = $1 LIMIT 1",
        interactive_id
    )
    .fetch_one(&mut *conn)
    .await?;

    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
        return Err(sqlx::Error::RowNotFound);
    }
    refuse_scene_if_paused_pg(conn, scene_id).await?;

    sqlx::query!(
        "DELETE FROM interactives WHERE interactive_id = $1",
        interactive_id
    )
    .execute(&mut *conn)
    .await?;

    announce(conn, scene_id, "deleted", interactive_id, user_id).await;
    Ok(true)
}

pub(crate) async fn reset_interactive_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
) -> GraphQLResult<super::queries::interactives::GraphQLInteractive> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let row = reset_interactive(&mut conn, user_id, is_admin, interactive_id)
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to reset interactive (not found or not yours)"))?;

    Ok(gm_view(row))
}

async fn reset_interactive(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
) -> Result<crate::models::Interactive, sqlx::Error> {
    let scene_id = sqlx::query_scalar!(
        "SELECT scene_id FROM interactives WHERE interactive_id = $1 LIMIT 1",
        interactive_id
    )
    .fetch_one(&mut *conn)
    .await?;

    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
        return Err(sqlx::Error::RowNotFound);
    }
    refuse_scene_if_paused_pg(conn, scene_id).await?;

    let now = Utc::now().naive_utc();
    let row = sqlx::query_as!(
        crate::models::Interactive,
        "UPDATE interactives SET fired_at = NULL, updated_by = $2, updated_at = $3
         WHERE interactive_id = $1
         RETURNING interactive_id, scene_id, subject_kind, subject_ref, geometry, effect_id,
                   effect_config, trigger, activation, fire_mode, fired_at, created_by,
                   updated_by, created_at, updated_at, level_id",
        interactive_id,
        user_id,
        now,
    )
    .fetch_one(&mut *conn)
    .await?;

    announce(conn, scene_id, "reset", interactive_id, user_id).await;
    Ok(row)
}

#[cfg(test)]
pub(crate) async fn activate_interactive_impl(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
) -> GraphQLResult<GraphQLActivationResult> {
    activate_interactive_as(state, user_id, is_admin, interactive_id, None).await
}

/// Activation, naming the token that acts.
pub(crate) async fn activate_interactive_as(
    state: &crate::state::AppState,
    user_id: Uuid,
    is_admin: bool,
    interactive_id: Uuid,
    token_id: Option<Uuid>,
) -> GraphQLResult<GraphQLActivationResult> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let conn = &mut *conn;

    let loaded = crate::interaction::load(conn, interactive_id)
        .await
        .map_err(|_| Error::new("Interactive not found"))?;

    let world_id = world_id_for_scene_pg(conn, loaded.row.scene_id).await?;
    let actor = crate::world::twins::actor_in_world(conn, user_id, is_admin, world_id).await;
    if actor.role.is_none() && !actor.is_site_admin {
        return Err(Error::new("Not a member of this world"));
    }
    refuse_if_paused_pg(conn, world_id).await?;
    let runs_the_world = actor.runs_the_world();

    let outcome = loaded.outcome(runs_the_world);
    let mut result = GraphQLActivationResult::from_outcome(outcome);

    // Scene levels. A way between floors has to know who is going, and
    // it is settled before anything is claimed or raised. A *region* is
    // walked into, not clicked: the server sees that move land
    // (`level_travel::on_entering`), so a click on one does nothing.
    let travels = crate::level_travel::is_travel(&loaded.row);
    if travels && loaded.row.subject_kind == "region" {
        return Ok(GraphQLActivationResult::from_outcome(
            ActivationOutcome::NoEffect,
        ));
    }
    let traveller = if travels
        && matches!(
            outcome,
            ActivationOutcome::Performed | ActivationOutcome::Requested
        ) {
        Some(
            crate::level_travel::traveller_for_click(
                conn,
                &loaded.row,
                token_id,
                user_id,
                is_admin,
            )
            .await
            .map_err(Error::new)?,
        )
    } else {
        None
    };

    match outcome {
        ActivationOutcome::Requested => {
            let request_id = crate::interaction::raise_request(
                conn,
                interactive_id,
                loaded.row.scene_id,
                user_id,
            )
            .await
            .map_err(|e| Error::new(format!("Failed to raise request: {e}")))?;
            if let Some(token_id) = traveller {
                crate::level_travel::remember_traveller(conn, request_id, token_id)
                    .await
                    .map_err(|_| Error::new("Failed to raise request"))?;
            }
            result.request_id = Some(request_id);
            let _ = record_world_event_pg(
                conn,
                world_id,
                EVENT_CODE_INTERACTION_REQUEST,
                Some(serde_json::json!({
                    "action": "raised",
                    "request_id": request_id,
                    "interactive_id": interactive_id,
                    "scene_id": loaded.row.scene_id,
                })),
                user_id,
            )
            .await;
        }
        ActivationOutcome::Performed => {
            // Claim the single firing *conditionally*, so two players
            // clicking one `once` interactive resolve to one outcome
            // rather than both believing they were first (SC-005).
            if loaded.fire_mode() == FireMode::Once
                && !claim_firing(conn, interactive_id, user_id).await?
            {
                return Ok(GraphQLActivationResult::from_outcome(
                    ActivationOutcome::Refused {
                        reason: thunderforge_canvas_core::interaction::RefusalReason::AlreadyFired,
                    },
                ));
            }
            result.effect_id = loaded.row.effect_id.clone();
            result.effect_config = loaded.row.effect_config.clone().map(Json);

            if let Some(token_id) = traveller {
                crate::level_travel::travel(conn, token_id, &loaded.row, user_id)
                    .await
                    .map_err(|e| Error::new(e.to_string()))?;
            }

            // The authoritative half. The engine applies the same change
            // locally for responsiveness, but a door that only swung in
            // one browser is a door that closes again on reload.
            let changed_subject = match &loaded.row.effect_id {
                Some(effect_id) => crate::interaction::perform(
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
                .map_err(|e| Error::new(format!("Failed to perform effect: {e}")))?,
                None => crate::interaction::Performed::default(),
            };
            if let Some(subject) = changed_subject.door {
                // Through the one announcer, so an approved request opens
                // the door on every board exactly as a direct activation
                // does. This path was missed when the others were fixed,
                // and the server test for it is what noticed.
                announce_door(conn, loaded.row.scene_id, subject, user_id).await;
            }
            if runs_the_world {
                result.notices = changed_subject.notices.clone();
            }
            if changed_subject.lights_changed {
                // The existing light code, reused rather than replaced.
                // A switch changing lighting and a Game Master editing a
                // lamp are the same fact to a client: re-read the scene's
                // lights and re-resolve shadows.
                let _ = record_world_event_pg(
                    conn,
                    world_id,
                    crate::world_events::EVENT_CODE_LIGHT_SOURCE_CHANGED,
                    Some(serde_json::json!({
                        "action": "updated",
                        "scene_id": loaded.row.scene_id,
                    })),
                    user_id,
                )
                .await;
            }

            let _ = record_world_event_pg(
                conn,
                world_id,
                EVENT_CODE_INTERACTIVE_CHANGED,
                Some(serde_json::json!({
                    "action": "activated",
                    "interactive_id": interactive_id,
                    "scene_id": loaded.row.scene_id,
                    "effect_id": loaded.row.effect_id,
                })),
                user_id,
            )
            .await;
        }
        // Refused, Unavailable and NoEffect change nothing and are
        // announced to nobody. An interactive that did not run is not
        // news for the rest of the table.
        _ => {}
    }

    Ok(result)
}

#[path = "mutations_interactives_support.rs"]
mod support;
pub(crate) use support::decide_request_impl;
use support::*;

#[cfg(test)]
#[path = "mutations_interactives_tests.rs"]
mod tests;
