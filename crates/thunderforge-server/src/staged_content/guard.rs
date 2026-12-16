//! Spec 048 FR-036, FR-036a, FR-037a: content the world has not adopted is
//! not usable in play, and the server says why.
//!
//! The play field is never sent a staged piece (T036), so only a client that
//! was not composed by the server can name one. A staged link has no world
//! row, so a play path names it in one of two ways:
//!
//! - by the piece's own id, where it takes an ability or item id
//!   (`makeAttack`, the share links);
//! - by the link's id, where it takes an inventory entry (`adjustInventoryQuantity`,
//!   which is how an item is spent).
//!
//! Each finds the piece here, and refuses with `CONTENT_NOT_ADOPTED` and the
//! sentence below. A piece is found only for someone who could already see it:
//! the attacker's own links, its bringer, or whoever manages the world's
//! content. Anyone else gets the path's ordinary "not found", so the refusal
//! never reveals a piece.
//!
//! `rollCheck` takes a check the system declared, never content, so it cannot
//! name a piece at all.

use async_graphql::{Error, ErrorExtensions};
use uuid::Uuid;

use crate::auth::world_membership::ManagesContentError;
use crate::staged_content::StagedState;
use crate::state::AppState;

/// The refusal's code (contracts/graphql-sheet-import.md).
pub const NOT_ADOPTED_CODE: &str = "CONTENT_NOT_ADOPTED";

/// FR-036a: why, in the player's terms. The web client shows the same words
/// (`apps/web/src/api/notAdopted.ts`).
pub const NOT_ADOPTED: &str =
    "This came in with the character, and the Game Master has not adopted it yet.";

/// A piece that was named in play and has not been adopted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unadopted {
    pub staged_id: Uuid,
    pub world_id: Uuid,
    pub name: String,
    /// The character it was used on, when the path names one.
    pub actor_id: Option<Uuid>,
}

impl Unadopted {
    /// The refusal every play path returns.
    pub fn refusal(&self) -> Error {
        // The piece and the character ride along for the report
        // (`report::on_refusal`). Only someone who could already see the
        // piece is ever refused with it.
        let staged_id = self.staged_id.to_string();
        let actor_id = self.actor_id.map(|id| id.to_string());
        Error::new(NOT_ADOPTED).extend_with(move |_, ext| {
            ext.set("code", NOT_ADOPTED_CODE);
            ext.set("stagedId", staged_id.clone());
            if let Some(actor_id) = &actor_id {
                ext.set("actorId", actor_id.clone());
            }
        })
    }
}

/// The piece an attack names, if `id` is one of the attacker's staged links,
/// or any staged piece in the world for someone who runs it.
///
/// Diesel, for `combat::weapon` (area D) until it converts; see
/// [`named_by_attacker_pg`].
pub fn named_by_attacker(
    conn: &mut diesel::PgConnection,
    world_id: Uuid,
    actor_id: Option<Uuid>,
    runs_the_world: bool,
    id: Uuid,
) -> diesel::QueryResult<Option<Unadopted>> {
    use crate::schema::{world_actor_abilities, world_actor_inventory, world_staged_content};
    use diesel::prelude::*;
    let piece = world_staged_content::table
        .filter(world_staged_content::id.eq(id))
        .filter(world_staged_content::world_id.eq(world_id))
        .filter(world_staged_content::state.ne(StagedState::Adopted))
        .select(world_staged_content::name)
        .first::<String>(conn)
        .optional()?;
    let Some(name) = piece else {
        return Ok(None);
    };
    if !runs_the_world {
        let Some(actor_id) = actor_id else {
            return Ok(None);
        };
        let linked = diesel::select(diesel::dsl::exists(
            world_actor_abilities::table
                .filter(world_actor_abilities::actor_id.eq(actor_id))
                .filter(world_actor_abilities::staged_id.eq(id)),
        ))
        .get_result::<bool>(conn)?
            || diesel::select(diesel::dsl::exists(
                world_actor_inventory::table
                    .filter(world_actor_inventory::actor_id.eq(actor_id))
                    .filter(world_actor_inventory::staged_id.eq(id)),
            ))
            .get_result::<bool>(conn)?;
        if !linked {
            return Ok(None);
        }
    }
    Ok(Some(Unadopted {
        staged_id: id,
        world_id,
        name,
        actor_id,
    }))
}

/// [`named_by_attacker`] through sqlx (spec 109): the same reads.
pub async fn named_by_attacker_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    actor_id: Option<Uuid>,
    runs_the_world: bool,
    id: Uuid,
) -> Result<Option<Unadopted>, sqlx::Error> {
    let piece = sqlx::query_scalar!(
        "SELECT name FROM world_staged_content
         WHERE id = $1 AND world_id = $2 AND state <> $3
         LIMIT 1",
        id,
        world_id,
        StagedState::Adopted as StagedState,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(name) = piece else {
        return Ok(None);
    };
    if !runs_the_world {
        let Some(actor_id) = actor_id else {
            return Ok(None);
        };
        let linked = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT 1 FROM world_actor_abilities WHERE actor_id = $1 AND staged_id = $2
               ) AS "exists!""#,
            actor_id,
            id,
        )
        .fetch_one(&mut *conn)
        .await?
            || sqlx::query_scalar!(
                r#"SELECT EXISTS (
                       SELECT 1 FROM world_actor_inventory WHERE actor_id = $1 AND staged_id = $2
                   ) AS "exists!""#,
                actor_id,
                id,
            )
            .fetch_one(&mut *conn)
            .await?;
        if !linked {
            return Ok(None);
        }
    }
    Ok(Some(Unadopted {
        staged_id: id,
        world_id,
        name,
        actor_id,
    }))
}

/// The piece an inventory entry carries, if it is a staged one.
///
/// Diesel, for `graphql::mutations_inventory` (area B2) until it converts;
/// see [`carried_by_entry_pg`].
pub fn carried_by_entry(
    conn: &mut diesel::PgConnection,
    entry_id: Uuid,
) -> diesel::QueryResult<Option<Unadopted>> {
    use crate::schema::{world_actor_inventory, world_staged_content};
    use diesel::prelude::*;
    world_actor_inventory::table
        .inner_join(world_staged_content::table)
        .filter(world_actor_inventory::id.eq(entry_id))
        .filter(world_actor_inventory::item_id.is_null())
        .filter(world_staged_content::state.ne(StagedState::Adopted))
        .select((
            world_staged_content::id,
            world_staged_content::world_id,
            world_staged_content::name,
            world_actor_inventory::actor_id,
        ))
        .first::<(Uuid, Uuid, String, Uuid)>(conn)
        .optional()
        .map(|found| {
            found.map(|(staged_id, world_id, name, actor_id)| Unadopted {
                staged_id,
                world_id,
                name,
                actor_id: Some(actor_id),
            })
        })
}

/// [`carried_by_entry`] through sqlx (spec 109): the same read.
pub async fn carried_by_entry_pg(
    conn: &mut sqlx::PgConnection,
    entry_id: Uuid,
) -> Result<Option<Unadopted>, sqlx::Error> {
    let found = sqlx::query!(
        "SELECT s.id, s.world_id, s.name, i.actor_id
         FROM world_actor_inventory AS i
         INNER JOIN world_staged_content AS s ON s.id = i.staged_id
         WHERE i.id = $1 AND i.item_id IS NULL AND s.state <> $2
         LIMIT 1",
        entry_id,
        StagedState::Adopted as StagedState,
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(found.map(|row| Unadopted {
        staged_id: row.id,
        world_id: row.world_id,
        name: row.name,
        actor_id: Some(row.actor_id),
    }))
}

/// The piece a share names, for its bringer or someone who manages the
/// world's content.
pub async fn named_by_sharer(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<Unadopted>, sqlx::Error> {
    let piece = sqlx::query!(
        "SELECT world_id, name, player_user_id FROM world_staged_content
         WHERE id = $1 AND state <> $2
         LIMIT 1",
        id,
        StagedState::Adopted as StagedState,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = piece else {
        return Ok(None);
    };
    let (world_id, name, brought_by) = (row.world_id, row.name, row.player_user_id);
    let sees_it = brought_by == user_id
        || match super::require_manages_content_pg(conn, world_id, user_id).await {
            Ok(_) => true,
            Err(ManagesContentError::Database(error)) => {
                return Err(sqlx::Error::Protocol(error));
            }
            Err(_) => false,
        };
    Ok(sees_it.then_some(Unadopted {
        staged_id: id,
        world_id,
        name,
        actor_id: None,
    }))
}

/// The share paths' check: refused if `id` is a piece the caller can see and
/// the world has not adopted.
pub async fn refuse_share(state: &AppState, user_id: Uuid, id: Uuid) -> async_graphql::Result<()> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let found = named_by_sharer(&mut conn, user_id, id)
        .await
        .map_err(|_| Error::new("Failed to read the piece"))?;
    match found {
        Some(piece) => Err(piece.refusal()),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
