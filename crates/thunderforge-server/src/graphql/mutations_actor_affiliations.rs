//! Spec 132: setting the home town or faction of one actor or several.
//!
//! All of them get it or none do. Whoever runs the world may set it on any
//! actor; a player only on the character they play. Nothing here writes to
//! the lore: an entry is linked to, never changed.

use std::collections::{BTreeSet, HashSet};

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::actor_affiliations::{AffiliationKind, MAX_TEXT, one_line};
use crate::auth::lore_visibility::is_lore_visible_pg;
use crate::auth::npc_visibility::{Visibility, retain_visible_sync_pg};
use crate::auth::viewer::Viewer;
use crate::auth::world_membership::require_world_member_pg;
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// The most actors one call may set.
const MAX_ACTORS: usize = 200;

const NOT_FOUND: &str = "Actor not found";
const NOT_YOURS: &str = "You can set the home town and faction of the character you play, no other";
const NO_SUCH_ENTRY: &str = "Choose a place or faction from this world's lore";

/// Give one of `loreEntryId` and `text`. Neither clears it.
#[derive(InputObject, Clone, Debug)]
pub struct SetActorsAffiliationInput {
    /// 1 to 200 actors of one world.
    pub actor_ids: Vec<Uuid>,
    pub kind: AffiliationKind,
    /// A location for a home town, a faction for a faction.
    pub lore_entry_id: Option<Uuid>,
    /// Up to 120 characters. Everyone who sees the actor sees it.
    pub text: Option<String>,
}

fn failed(_: sqlx::Error) -> Error {
    Error::new("Failed to save where the actors belong")
}

/// Locks the actors, in one order whoever asks, and answers their world.
/// Refuses, all in the same words, an actor that is missing or that the
/// viewer may not see.
async fn lock_visible(
    conn: &mut PgConnection,
    viewer: Viewer,
    actor_ids: &[Uuid],
) -> GraphQLResult<Uuid> {
    let rows = sqlx::query!(
        "SELECT id, world_id, owned_by, is_npc, visible_to_players, actor_type
         FROM world_actors WHERE id = ANY($1) ORDER BY id FOR UPDATE",
        actor_ids,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(failed)?;
    let asked = rows.len();
    let Some(world_id) = rows.first().map(|row| row.world_id) else {
        return Err(Error::new(NOT_FOUND));
    };
    let one_world = rows.iter().all(|row| row.world_id == world_id);
    let people = rows
        .iter()
        .all(|row| matches!(row.actor_type.as_str(), "character" | "npc"));
    // An actor of a second world counts as missing: naming it would tell
    // somebody it exists.
    if asked != actor_ids.len()
        || !one_world
        || !(viewer.is_admin
            || require_world_member_pg(conn, viewer.user_id, world_id)
                .await
                .is_ok())
    {
        return Err(Error::new(NOT_FOUND));
    }
    let seen = retain_visible_sync_pg(conn, viewer, world_id, rows, |row| Visibility {
        id: row.id,
        owned_by: row.owned_by,
        is_npc: row.is_npc,
        visible_to_players: row.visible_to_players,
    })
    .await
    .map_err(failed)?;
    if seen.len() != asked {
        return Err(Error::new(NOT_FOUND));
    }
    if !people {
        return Err(Error::new(
            "Only characters and NPCs have a home town or faction",
        ));
    }
    Ok(world_id)
}

/// Whether every one of these actors is the character this viewer plays.
async fn plays_all(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    actor_ids: &[Uuid],
) -> GraphQLResult<bool> {
    let played: HashSet<Uuid> = sqlx::query_scalar!(
        "SELECT c.actor_id FROM world_actor_claims c
         JOIN world_members m ON m.id = c.world_member_id
         JOIN world_actors a ON a.id = c.actor_id
         WHERE m.user_id = $1 AND m.world_id = $2 AND NOT a.is_npc",
        viewer.user_id,
        world_id,
    )
    .fetch_all(conn)
    .await
    .map_err(failed)?
    .into_iter()
    .filter(|id| viewer.as_character.is_none_or(|character| character == *id))
    .collect();
    Ok(actor_ids.iter().all(|id| played.contains(id)))
}

/// Refuses an entry that is missing, elsewhere, unreadable, taken down or of
/// another kind, all in the same words. The entry stays until the commit.
async fn require_entry(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    kind: AffiliationKind,
    entry_id: Uuid,
) -> GraphQLResult<()> {
    let fits = sqlx::query_scalar!(
        "SELECT id FROM world_lore_entries
         WHERE id = $1 AND world_id = $2 AND kind = $3 FOR KEY SHARE",
        entry_id,
        world_id,
        kind.lore_kind(),
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(failed)?
    .is_some();
    let readable = fits
        && is_lore_visible_pg(conn, viewer, entry_id)
            .await
            .map_err(failed)?
        && crate::moderation::taken_down_among_pg(conn, "world_lore_entry", &[entry_id])
            .await
            .map_err(failed)?
            .is_empty();
    if readable {
        Ok(())
    } else {
        Err(Error::new(NO_SUCH_ENTRY))
    }
}

/// Testable core of `setActorsAffiliation`. Answers the actors it set.
pub async fn set_actors_affiliation_impl(
    state: &AppState,
    viewer: Viewer,
    input: SetActorsAffiliationInput,
) -> GraphQLResult<Vec<Uuid>> {
    let actor_ids: Vec<Uuid> = input
        .actor_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if actor_ids.is_empty() || actor_ids.len() > MAX_ACTORS {
        return Err(Error::new(format!("Choose 1 to {MAX_ACTORS} actors")));
    }
    let text = input
        .text
        .as_deref()
        .map(one_line)
        .filter(|text| !text.is_empty());
    if text.is_some() && input.lore_entry_id.is_some() {
        return Err(Error::new("Give a lore entry or a text, not both"));
    }
    if text
        .as_ref()
        .is_some_and(|text| text.chars().count() > MAX_TEXT)
    {
        return Err(Error::new(format!("Use {MAX_TEXT} characters or fewer")));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let mut tx = conn.begin().await.map_err(failed)?;
    let world_id = lock_visible(&mut tx, viewer, &actor_ids).await?;
    if !viewer.runs_world_pg(&mut tx, world_id).await
        && !plays_all(&mut tx, viewer, world_id, &actor_ids).await?
    {
        return Err(Error::new(NOT_YOURS));
    }
    refuse_if_paused_pg(&mut tx, world_id).await?;
    if let Some(entry_id) = input.lore_entry_id {
        require_entry(&mut tx, viewer, world_id, input.kind, entry_id).await?;
    }

    if text.is_none() && input.lore_entry_id.is_none() {
        sqlx::query!(
            "DELETE FROM world_actor_affiliations WHERE actor_id = ANY($1) AND kind = $2",
            &actor_ids,
            input.kind.as_db_str(),
        )
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    } else {
        sqlx::query!(
            "INSERT INTO world_actor_affiliations
                 (actor_id, kind, lore_entry_id, text, created_by, updated_by)
             SELECT id, $2, $3, $4, $5, $5 FROM unnest($1::uuid[]) AS id
             ON CONFLICT (actor_id, kind) DO UPDATE
             SET lore_entry_id = EXCLUDED.lore_entry_id, text = EXCLUDED.text,
                 updated_by = EXCLUDED.updated_by, updated_at = now()",
            &actor_ids,
            input.kind.as_db_str(),
            input.lore_entry_id,
            text,
            viewer.user_id,
        )
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    }
    sqlx::query!(
        "UPDATE world_actors SET updated_at = $2 WHERE id = ANY($1)",
        &actor_ids,
        chrono::Utc::now().naive_utc(),
    )
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)?;

    announce(&mut conn, world_id, &actor_ids, viewer.user_id).await;
    Ok(actor_ids)
}

/// Tells every seat to read these actors again. One event for all of them,
/// with their ids and nothing about what was set.
async fn announce(conn: &mut PgConnection, world_id: Uuid, actor_ids: &[Uuid], user_id: Uuid) {
    let mut payload = serde_json::json!({
        "action": "changed",
        "actorIds": actor_ids,
        "dataType": "affiliation",
    });
    if let [only] = actor_ids {
        payload["actorId"] = serde_json::json!(only);
    }
    let _ = crate::world_events::record_world_event_pg(
        conn,
        world_id,
        crate::world_events::EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(payload),
        user_id,
    )
    .await;
}

#[derive(Default)]
pub struct ActorAffiliationsMutation;

#[async_graphql::Object]
impl ActorAffiliationsMutation {
    /// Set or clear the home town or faction of one or several actors: all
    /// of them, or none if one is refused. Name a lore entry of the right
    /// kind (a location, a faction) or give a text. The Game Master may do
    /// it for any actor, a player for the character they play. No lore
    /// entry is changed.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn set_actors_affiliation(
        &self,
        ctx: &Context<'_>,
        input: SetActorsAffiliationInput,
    ) -> GraphQLResult<Vec<Uuid>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let viewer = Viewer::caller(user.user_id, user.is_admin);
        set_actors_affiliation_impl(state, viewer, input).await
    }
}
