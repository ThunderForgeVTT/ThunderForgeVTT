//! Interactive elements, server side: the registry, and the rules the
//! GraphQL layer obeys.
//!
//! # What is here and what is deliberately not
//!
//! The *rules* live in `thunderforge_canvas_core::interaction` — which effect
//! may attach to which subject, what configuration is valid, and the
//! activation truth table. They live there because that crate's tests execute
//! and the engine crate's do not, and because the engine, the server and the
//! web app must all agree on one definition rather than three.
//!
//! What is here is the part that needs a database: assembling the registry
//! from what this build compiled in, loading an interactive and everything the
//! decision depends on, and the approval lifecycle.
//!
//! The distinction matters when reading `resolve_activation` below. This
//! module's job is to gather facts and obey the answer, never to re-derive it.
//! A second copy of the truth table here would be a second thing to keep
//! right.
//!
//! See `docs/adrs/20260830-054-interaction_effect_contribution_seam.md`.

use std::sync::OnceLock;

use sqlx::PgConnection;
use uuid::Uuid;

use thunderforge_canvas_core::interaction::{
    Activation, ActivationContext, ActivationOutcome, EffectDeclaration, EffectRegistry, FireMode,
};

/// Every effect this build can perform.
///
/// # Why this list is code and not configuration
///
/// An effect is a capability of the build, not content that varies per world.
/// Expressed as data — a manifest, a table — a deployment could declare an
/// effect no code performs, which is the dead-option problem arriving from the
/// other direction: a Game Master offered something that silently does
/// nothing.
///
/// Adding a contributor is one line here plus a declaration set in the module
/// that owns the subsystem. Nothing in the interaction core changes, which is
/// the property `scripts/verify.mjs` checks textually.
fn contributions() -> Vec<Vec<EffectDeclaration>> {
    vec![
        // Contributors are added here as their subsystems gain the ability to
        // be triggered. An empty list is a legitimate build: the seam then
        // offers nothing, which is correct rather than broken.
        thunderforge_canvas_core::lore_link::effects(),
        thunderforge_canvas_core::wall::interaction_effects(),
        thunderforge_canvas_core::lighting::interaction_effects(),
        thunderforge_canvas_core::navigation::effects(),
        // Spec 031 US3. Declared here as well as in the engine, because this
        // is the list authoring validates against: without it the server
        // refuses to author an `item.pickup`, and the effect would exist in
        // the engine while being unreachable from the interaction tool.
        thunderforge_canvas_core::item::effects(),
        // Spec 030 US7. A contributor that exists only to be added and
        // removed; see its module docs. Compiled out with one line in
        // `thunderforge-canvas-core`'s manifest, and nothing else changes.
        #[cfg(feature = "seam-probe")]
        thunderforge_canvas_core::seam_probe::effects(),
    ]
}

/// The assembled registry, built once.
///
/// # Why a collision is a panic
///
/// Two contributors declaring one id is a programming error in *this build*,
/// discovered at startup, with a fix that is a source change. There is no
/// runtime recovery that makes sense: serving with one of the two silently
/// dropped would mean a Game Master's authored interactive stops working for
/// reasons nothing reports.
///
/// A collision found later — when a GM happens to author one of the two — is a
/// collision found at the table, mid-session, by the people least able to do
/// anything about it. Failing loudly at boot is the kinder end of that trade.
pub fn registry() -> &'static EffectRegistry {
    static REGISTRY: OnceLock<EffectRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        EffectRegistry::assemble(contributions())
            .expect("effect declarations collide — this is a build error, not a runtime one")
    })
}

/// Whether a stored `effect_id` is something this build can still perform.
///
/// Absence is detected *here*, by comparing against the registry — never by
/// dispatching and observing that nothing happened. A Bevy event is
/// fire-and-forget and cannot report that nobody listened (FR-041).
pub fn is_available(effect_id: Option<&str>) -> bool {
    match effect_id {
        // No effect is not the same as an absent one. Scenery is available in
        // the only sense that matters: nothing is missing.
        None => true,
        Some(id) => registry().contains(id),
    }
}

/// Perform an effect that changes stored state, authoritatively.
///
/// # Why this exists beside the registry rather than inside it
///
/// The engine dispatches locally so a change is visible immediately, and the
/// server is the authority on whether it happened at all. Every effect whose
/// result outlives the frame — a door swinging, a lock turning, a secret being
/// revealed — has to be written here or a reload would undo it.
///
/// Each contributor performs its own. This function is a list of them and
/// nothing more; it does not know what any of them do, which is why adding one
/// is a line here plus a module, never an edit to the rules.
///
/// Returns what changed, so the caller can announce it. A default answer means
/// nothing durable happened, which covers both an effect that lives entirely in
/// the client (opening a lore page) and one that asked for something that no
/// longer makes sense.
pub async fn perform(
    conn: &mut PgConnection,
    effect_id: &str,
    config: &serde_json::Value,
    scene_id: Uuid,
) -> Result<Performed, sqlx::Error> {
    if crate::door_effects::handles(effect_id) {
        let wall = crate::door_effects::perform(conn, effect_id, config, scene_id).await?;
        return Ok(Performed {
            door: wall,
            lights_changed: false,
            notices: Vec::new(),
        });
    }
    if crate::light_effects::handles(effect_id) {
        let switched = crate::light_effects::perform(conn, effect_id, config, scene_id).await?;
        let notices = if switched.missing.is_empty() {
            Vec::new()
        } else {
            // Reported rather than pruned. Pruning would edit a Game Master's
            // authored configuration as a side effect of a player's click, and
            // they may be about to put the lamp back.
            vec![format!(
                "{} of the lights this switch names {} no longer in the scene. The rest still work.",
                switched.missing.len(),
                if switched.missing.len() == 1 {
                    "is"
                } else {
                    "are"
                }
            )]
        };
        return Ok(Performed {
            door: None,
            lights_changed: !switched.changed.is_empty(),
            notices,
        });
    }
    // An effect nobody performs server-side is not an error. `lore.open`
    // changes nothing that outlives the click, and asking the server to record
    // that somebody read a page would be a surveillance surface with no
    // purpose.
    Ok(Performed::default())
}

/// What a performed effect changed, so the caller knows what to announce.
///
/// Named facts rather than a bare id, because the two subsystems here change
/// different things and a client reacts differently: a door re-resolves vision
/// and movement, and a light re-resolves shadows.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Performed {
    /// The wall that changed, if one did.
    pub door: Option<Uuid>,
    /// Whether any light changed.
    pub lights_changed: bool,
    /// Things the Game Master should know about, in their own language.
    ///
    /// Chiefly: this switch names something that is no longer in the scene.
    /// The rest of it still ran, and the GM is told about the part that did
    /// not — because a switch that silently does four fifths of its job is
    /// how a GM concludes the whole thing is broken (US3 scenario 3, FR-019).
    ///
    /// Never shown to a player. It is a note about the *authoring*, and a
    /// player has no use for it and no way to act on it.
    pub notices: Vec<String>,
}

/// An interactive and everything the activation decision depends on.
pub struct LoadedInteractive {
    pub row: crate::models::Interactive,
    /// Whether the subject refuses player state changes — a locked door.
    pub subject_locked: bool,
}

impl LoadedInteractive {
    pub fn activation(&self) -> Activation {
        // An unrecognised stored spelling falls back to the *most* restrictive
        // mode rather than the least. A corrupt row must not become an open
        // door.
        Activation::from_str_loose(&self.row.activation).unwrap_or(Activation::GmOnly)
    }

    pub fn fire_mode(&self) -> FireMode {
        FireMode::from_str_loose(&self.row.fire_mode).unwrap_or(FireMode::Always)
    }

    /// Gather the facts and let `canvas-core` decide.
    pub fn context(&self, actor_is_gm: bool) -> ActivationContext {
        ActivationContext {
            actor_is_gm,
            has_effect: self.row.effect_id.is_some(),
            effect_available: is_available(self.row.effect_id.as_deref()),
            subject_locked: self.subject_locked,
            activation: self.activation(),
            fire_mode: self.fire_mode(),
            has_fired: self.row.fired_at.is_some(),
        }
    }

    pub fn outcome(&self, actor_is_gm: bool) -> ActivationOutcome {
        thunderforge_canvas_core::interaction::resolve_activation(self.context(actor_is_gm))
    }
}

/// Load one interactive, and whatever its subject says about permission.
pub async fn load(
    conn: &mut PgConnection,
    interactive_id: Uuid,
) -> Result<LoadedInteractive, sqlx::Error> {
    let row = sqlx::query_as!(
        crate::models::Interactive,
        "SELECT interactive_id, scene_id, subject_kind, subject_ref, geometry, effect_id,
                effect_config, trigger, activation, fire_mode, fired_at, created_by,
                updated_by, created_at, updated_at, level_id
         FROM interactives WHERE interactive_id = $1 LIMIT 1",
        interactive_id
    )
    .fetch_one(&mut *conn)
    .await?;

    // A door's lock lives on the wall, because the lock is a property of the
    // door rather than of the interactive pointing at it. Two interactives on
    // one door therefore cannot disagree about whether it is locked.
    let subject_locked = match (row.subject_kind.as_str(), row.subject_ref) {
        ("door", Some(wall_id)) => sqlx::query_scalar!(
            "SELECT locked FROM walls WHERE wall_id = $1 LIMIT 1",
            wall_id
        )
        .fetch_optional(&mut *conn)
        .await?
        .unwrap_or(false),
        _ => false,
    };

    Ok(LoadedInteractive {
        row,
        subject_locked,
    })
}

/// Every interactive on a scene.
pub async fn for_scene(
    conn: &mut PgConnection,
    scene_id: Uuid,
) -> Result<Vec<crate::models::Interactive>, sqlx::Error> {
    // Stable order, so a token crossing two overlapping regions at once
    // fires them reproducibly rather than however the planner felt.
    sqlx::query_as!(
        crate::models::Interactive,
        "SELECT interactive_id, scene_id, subject_kind, subject_ref, geometry, effect_id,
                effect_config, trigger, activation, fire_mode, fired_at, created_by,
                updated_by, created_at, updated_at, level_id
         FROM interactives WHERE scene_id = $1 ORDER BY interactive_id ASC",
        scene_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// Delete every interactive whose subject has gone.
///
/// A door on a deleted wall is not a thing. Done explicitly rather than by a
/// foreign key because `subject_ref` points at two tables and which one is
/// decided by `subject_kind`.
pub async fn drop_for_subject(
    conn: &mut PgConnection,
    subject_ref: Uuid,
) -> Result<usize, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM interactives WHERE subject_ref = $1",
        subject_ref
    )
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() as usize)
}

// ---------------------------------------------------------------------------
// Approval requests
// ---------------------------------------------------------------------------

pub const REQUEST_PENDING: &str = "pending";
pub const REQUEST_APPROVED: &str = "approved";
pub const REQUEST_REFUSED: &str = "refused";
pub const REQUEST_CANCELLED: &str = "cancelled";

/// Raise a request for a Game Master to decide.
pub async fn raise_request(
    conn: &mut PgConnection,
    interactive_id: Uuid,
    scene_id: Uuid,
    requested_by: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let now = chrono::Utc::now().naive_utc();
    let request_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO interaction_requests
             (request_id, interactive_id, scene_id, requested_by, state,
              created_by, updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $4, $4, $6, $6)",
        request_id,
        interactive_id,
        scene_id,
        requested_by,
        REQUEST_PENDING,
        now,
    )
    .execute(&mut *conn)
    .await?;
    Ok(request_id)
}

/// Everything still waiting on a decision in this scene.
pub async fn pending_for_scene(
    conn: &mut PgConnection,
    scene_id: Uuid,
) -> Result<Vec<crate::models::InteractionRequest>, sqlx::Error> {
    sqlx::query_as!(
        crate::models::InteractionRequest,
        "SELECT request_id, interactive_id, scene_id, requested_by, state, decided_by,
                decided_at, created_by, updated_by, created_at, updated_at, token_id
         FROM interaction_requests
         WHERE scene_id = $1 AND state = $2
         ORDER BY created_at ASC",
        scene_id,
        REQUEST_PENDING,
    )
    .fetch_all(&mut *conn)
    .await
}

/// Move a pending request to a decided state.
///
/// Returns whether anything changed. The filter on `pending` is what makes a
/// second decision on the same request a no-op rather than an overwrite: two
/// Game Masters clicking approve and refuse must not race into whichever
/// transaction committed last.
pub async fn decide(
    conn: &mut PgConnection,
    request_id: Uuid,
    state: &str,
    decided_by: Uuid,
) -> Result<bool, sqlx::Error> {
    let now = chrono::Utc::now().naive_utc();
    let changed = sqlx::query!(
        "UPDATE interaction_requests
         SET state = $3, decided_by = $4, decided_at = $5, updated_by = $4, updated_at = $5
         WHERE request_id = $1 AND state = $2",
        request_id,
        REQUEST_PENDING,
        state,
        decided_by,
        now,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(changed > 0)
}

/// Cancel every pending request raised by someone who has left.
///
/// Cancelled rather than left pending: a Game Master should not be asked to
/// decide something for a player who is no longer at the table, and a queue
/// that accumulates those is a queue nobody trusts.
pub async fn cancel_for_requester(
    conn: &mut PgConnection,
    scene_id: Uuid,
    requested_by: Uuid,
) -> Result<usize, sqlx::Error> {
    let now = chrono::Utc::now().naive_utc();
    let done = sqlx::query!(
        "UPDATE interaction_requests
         SET state = $4, updated_by = $3, updated_at = $5
         WHERE scene_id = $1 AND requested_by = $3 AND state = $2",
        scene_id,
        REQUEST_PENDING,
        requested_by,
        REQUEST_CANCELLED,
        now,
    )
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_assembles() {
        // If two contributors ever collide, this fails here rather than at
        // somebody's table.
        let _ = registry();
    }

    #[test]
    fn scenery_is_available_because_nothing_is_missing() {
        assert!(is_available(None));
    }

    #[test]
    fn the_lore_contributor_is_in_this_build() {
        assert!(is_available(Some(
            thunderforge_canvas_core::lore_link::OPEN
        )));
    }

    #[test]
    fn an_effect_no_contributor_declares_is_unavailable_rather_than_dispatched() {
        // FR-041. Detected by asking the registry — never by dispatching and
        // watching nothing happen, which an event cannot report.
        assert!(!is_available(Some("audio.play")));
    }

    #[test]
    fn an_interactive_whose_subsystem_is_gone_is_unavailable_and_still_intact() {
        // FR-041, at the server. Three separate claims, and the second and
        // third are what stop a Game Master losing work:
        //
        //   1. It resolves to `Unavailable`, not to a refusal or an error.
        //   2. Nothing about the row changes — it is not repaired, and it is
        //      certainly not deleted.
        //   3. Detection is a registry lookup, never "we dispatched and
        //      nothing happened", which a fire-and-forget event cannot report.
        let row = crate::models::Interactive {
            interactive_id: Uuid::nil(),
            scene_id: Uuid::nil(),
            subject_kind: String::from("prop"),
            subject_ref: Some(Uuid::nil()),
            geometry: None,
            // A build without audio, which is every build today.
            effect_id: Some(String::from("audio.play")),
            effect_config: Some(serde_json::json!({ "clip": "thunder" })),
            trigger: String::from("click"),
            activation: String::from("anyone"),
            fire_mode: String::from("always"),
            fired_at: None,
            created_by: Uuid::nil(),
            updated_by: Uuid::nil(),
            created_at: chrono::Utc::now().naive_utc(),
            updated_at: chrono::Utc::now().naive_utc(),
            level_id: Uuid::nil(),
        };
        let before = row.clone();
        let loaded = LoadedInteractive {
            row,
            subject_locked: false,
        };

        // Unavailable for everybody — the Game Master is not privileged into
        // running something this build cannot perform.
        assert_eq!(loaded.outcome(false), ActivationOutcome::Unavailable);
        assert_eq!(loaded.outcome(true), ActivationOutcome::Unavailable);

        // The stored configuration is untouched. Put the subsystem back and it
        // works again with nothing to restore.
        assert_eq!(loaded.row.effect_id, before.effect_id);
        assert_eq!(loaded.row.effect_config, before.effect_config);
    }

    #[tokio::test]
    async fn performing_an_unknown_effect_changes_nothing_rather_than_erroring() {
        // The other end of the same rule. If dispatch were ever reached for an
        // absent contributor, it must be inert — an error here would turn a
        // display state into a failure a Game Master has to clear.
        let state = crate::test_support::test_app_state();
        let mut conn = crate::db::acquire(&state.pg).await.expect("a connection");
        let performed = perform(
            &mut conn,
            "audio.play",
            &serde_json::json!({ "clip": "thunder" }),
            Uuid::now_v7(),
        )
        .await
        .expect("an unknown effect is not an error");
        assert_eq!(performed, Performed::default());
    }

    #[test]
    fn the_seam_probe_is_an_ordinary_member_of_the_registry() {
        // US7. It is offered exactly the way a real contributor is, with no
        // special case anywhere — otherwise its removal would prove nothing
        // about what removing a real one costs.
        assert!(is_available(Some(
            thunderforge_canvas_core::seam_probe::ECHO
        )));
        let declaration = registry()
            .get(thunderforge_canvas_core::seam_probe::ECHO)
            .expect("contributed");
        assert_eq!(declaration.namespace(), "probe");
    }

    #[test]
    fn a_corrupt_activation_spelling_closes_rather_than_opens() {
        let row = crate::models::Interactive {
            interactive_id: Uuid::nil(),
            scene_id: Uuid::nil(),
            subject_kind: String::from("prop"),
            subject_ref: Some(Uuid::nil()),
            geometry: None,
            effect_id: Some(String::from("thing.do")),
            effect_config: None,
            trigger: String::from("click"),
            activation: String::from("ANYONE"),
            fire_mode: String::from("always"),
            fired_at: None,
            created_by: Uuid::nil(),
            updated_by: Uuid::nil(),
            created_at: chrono::Utc::now().naive_utc(),
            updated_at: chrono::Utc::now().naive_utc(),
            level_id: Uuid::nil(),
        };
        let loaded = LoadedInteractive {
            row,
            subject_locked: false,
        };
        // Wrong case is not "anyone". A row this module cannot read must not
        // become the permissive answer.
        assert_eq!(loaded.activation(), Activation::GmOnly);
    }
}
