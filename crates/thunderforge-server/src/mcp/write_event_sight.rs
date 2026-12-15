//! Spec 107: who an assistant-write event (code 45) reaches.
//!
//! As a Game Master only roll reaches only those who run the world (spec 081
//! FR-005a), an assistant's write reaches a watcher who does not only when
//! that watcher may read what was written. The question is put to the read
//! paths themselves, so the answer is the one the watcher's own read would
//! get: nobody learns the id, kind or client of a hidden draft, a GM-only
//! ability or an unrevealed objective.

use uuid::Uuid;

use crate::auth::objective_visibility::ObjectiveSight;
use crate::auth::viewer::Viewer;
use crate::state::AppState;

use super::provenance::Kind;

/// Whether a watcher who does not run `world_id` may receive the event whose
/// payload is `payload`. Anything unreadable is withheld.
pub async fn reaches_player(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    payload: Option<&serde_json::Value>,
) -> bool {
    let Some(payload) = payload else {
        return false;
    };
    let kind = payload
        .get("kind")
        .and_then(|k| k.as_str())
        .and_then(Kind::parse);
    let id = payload
        .get("contentId")
        .and_then(|c| c.as_str())
        .and_then(|c| Uuid::parse_str(c).ok());
    let (Some(kind), Some(id)) = (kind, id) else {
        return false;
    };
    use crate::graphql::queries::{ability, actor, item, lore};
    match kind {
        Kind::LoreEntry => matches!(
            lore::lore_entry_impl(state, user_id, is_admin, world_id, &id.to_string()).await,
            Ok(Some(_))
        ),
        Kind::Ability => ability::ability_impl(state, user_id, is_admin, id)
            .await
            .is_ok_and(|row| row.world_id == world_id),
        Kind::Item => item::item_impl(state, user_id, is_admin, id)
            .await
            .is_ok_and(|row| row.world_id == world_id),
        Kind::Actor => actor::world_actors_impl(
            state,
            crate::auth::viewer::Viewer::caller(user_id, is_admin),
            world_id,
        )
        .await
        .is_ok_and(|actors| actors.iter().any(|a| a.id == id)),
        Kind::Objective | Kind::ObjectiveTask => {
            let Ok(mut conn) = state.db_pool.get() else {
                return false;
            };
            tokio::task::spawn_blocking(move || {
                let sight = ObjectiveSight::for_viewer(
                    &mut conn,
                    Viewer::caller(user_id, is_admin),
                    world_id,
                )?;
                if kind == Kind::Objective {
                    Ok(sight.sees_objective(id))
                } else {
                    sight.sees_task_by_id(&mut conn, id)
                }
            })
            .await
            .ok()
            .and_then(|r: diesel::QueryResult<bool>| r.ok())
            .unwrap_or(false)
        }
        // On a shelf, not in a world: never announced in one.
        Kind::CollectionEntry => false,
    }
}

#[cfg(test)]
#[path = "write_event_sight_tests.rs"]
mod tests;
