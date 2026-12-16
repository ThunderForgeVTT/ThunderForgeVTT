//! Doors: designation, lock, secrecy, and performing the effects they
//! contribute to the interaction seam.
//!
//! Spec 030, US2 and US4. This module is a *contributor*. It declares its
//! effects in `thunderforge_canvas_core::wall`, performs them here, and
//! nothing in the interaction core knows it exists — remove it and the seam
//! goes on working with three fewer effects.
//!
//! # What open, closed and locked mean
//!
//! Open blocks neither vision nor movement. Closed blocks exactly what the
//! wall's own profile says, so a closed window stays see-through and a closed
//! stone door does not. `locked` is a separate property governing *who may
//! change the state*, never the state itself.
//!
//! The rule itself lives in `canvas-core` (`Wall::blocking`), where it is
//! tested. This module moves rows.
//!
//! # One decision worth stating rather than burying
//!
//! A lock refuses a player who clicks *the door*. It does not refuse an effect
//! a Game Master authored — a lever that opens a barred portcullis is exactly
//! the puzzle a GM builds, and a lock that silently defeated their own lever
//! would be a trap in the authoring tool rather than a rule at the table.
//!
//! So: locked governs the hand on the door. What the GM wired up is the GM's
//! own instrument.

use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use thunderforge_canvas_core::wall::{
    DoorState, REVEAL, SET_LOCK, SET_STATE, requested_lock, requested_state, target_of,
};

/// Whether this module declared the effect.
pub fn handles(effect_id: &str) -> bool {
    matches!(effect_id, SET_STATE | SET_LOCK | REVEAL)
}

/// Perform one door effect, authoritatively.
///
/// Returns the wall it changed, so the caller can announce it. `None` means
/// the effect asked for something that no longer makes sense — a wall that has
/// been deleted, or a state nothing recognises — which is reported rather than
/// guessed at.
pub async fn perform(
    conn: &mut PgConnection,
    effect_id: &str,
    config: &serde_json::Value,
    scene_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    // A transaction, because the read below takes a row lock and a lock
    // outside one is released immediately — which would make it decoration
    // rather than protection.
    let mut tx = conn.begin().await?;
    let changed = perform_locked(&mut tx, effect_id, config, scene_id).await?;
    tx.commit().await?;
    Ok(changed)
}

async fn perform_locked(
    conn: &mut PgConnection,
    effect_id: &str,
    config: &serde_json::Value,
    scene_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let Some(target) = target_of(config).and_then(|t| Uuid::parse_str(t).ok()) else {
        return Ok(None);
    };

    // Scoped to the scene the interactive is on. An effect must not reach
    // across scenes, whatever a stored configuration claims — the interactive
    // belongs to one scene and so does everything it may touch.
    //
    // Locked for update, and the reason is `toggle`: it reads the current
    // state and writes the other one, so two players clicking the same door at
    // the same moment would otherwise both read "closed" and both write
    // "open" — or, worse, interleave into a state neither of them asked for.
    // Serialising the pair here is what makes concurrent activation resolve to
    // one answer (SC-005), and it is one line rather than a reconciliation
    // protocol.
    let existing = sqlx::query!(
        "SELECT door_state, locked, secret FROM walls
         WHERE wall_id = $1 AND scene_id = $2 LIMIT 1 FOR UPDATE",
        target,
        scene_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(existing) = existing else {
        return Ok(None);
    };
    let current = DoorState::from_str_loose(&existing.door_state);
    let now = chrono::Utc::now().naive_utc();

    match effect_id {
        SET_STATE => {
            let Some(next) = requested_state(config, current) else {
                return Ok(None);
            };
            // A wall that is not a door has no state to set. Turning one into
            // a door as a side effect of an activation would be an edit
            // nobody asked for.
            if current == DoorState::None {
                return Ok(None);
            }
            sqlx::query!(
                "UPDATE walls SET door_state = $2, updated_at = $3 WHERE wall_id = $1",
                target,
                next.as_str(),
                now,
            )
            .execute(&mut *conn)
            .await?;
        }
        SET_LOCK => {
            let Some(locked) = requested_lock(config) else {
                return Ok(None);
            };
            sqlx::query!(
                "UPDATE walls SET locked = $2, updated_at = $3 WHERE wall_id = $1",
                target,
                locked,
                now,
            )
            .execute(&mut *conn)
            .await?;
        }
        REVEAL => {
            // One-way, deliberately. Re-hiding a door the table has already
            // seen is a fiction problem, not a state problem, and no scenario
            // asks for it.
            sqlx::query!(
                "UPDATE walls SET secret = false, updated_at = $2 WHERE wall_id = $1",
                target,
                now,
            )
            .execute(&mut *conn)
            .await?;
        }
        _ => return Ok(None),
    }

    Ok(Some(target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_module_claims_exactly_what_it_declared() {
        // If these ever disagree, an authored effect validates and then
        // nothing performs it — the silent failure the whole seam is built to
        // avoid, arriving from the one direction the registry cannot catch.
        for declaration in thunderforge_canvas_core::wall::interaction_effects() {
            assert!(
                handles(&declaration.id),
                "{} is declared but not performed",
                declaration.id
            );
        }
    }

    #[test]
    fn nothing_else_is_claimed() {
        assert!(!handles(thunderforge_canvas_core::lore_link::OPEN));
        assert!(!handles("audio.play"));
    }
}
