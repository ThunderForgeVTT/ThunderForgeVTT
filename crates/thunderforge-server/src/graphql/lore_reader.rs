//! Spec 108 (FR-028): which secrets inside lore a reader may see, and the
//! text each reader is given. Every reader-facing string of lore (its
//! Markdown, rendered HTML, revisions, search hits and excerpts, previews)
//! goes through [`SecretSight::content`] first.

use std::collections::HashSet;

use async_graphql::{Context, Error, Result as GraphQLResult};
use diesel::PgConnection;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::markdown::blocks::content_for_reader;

/// What one reader may see of the secrets in one world's lore.
#[derive(Debug, Clone, Default)]
pub struct SecretSight {
    /// Those who run the world see every secret.
    all: bool,
    /// The secrets shown to the party or to a character this reader holds.
    shown: HashSet<(Uuid, String)>,
}

impl SecretSight {
    /// The sight of `viewer` in `world_id`. A Game Master seeing the world
    /// as a player sees as that player.
    /// A failed read shows no secret: secrets are kept by default.
    pub fn for_viewer(conn: &mut PgConnection, viewer: &Viewer, world_id: Uuid) -> Self {
        if viewer.runs_world(conn, world_id) {
            return Self::everything();
        }
        let held = match viewer.as_character {
            Some(character) => HashSet::from([character]),
            None => crate::auth::npc_visibility::held_in_world(conn, viewer.user_id, world_id)
                .unwrap_or_default(),
        };
        Self {
            all: false,
            shown: crate::auth::reveals::revealed_secrets(conn, world_id, &held)
                .unwrap_or_default(),
        }
    }

    /// Sees every secret: for the world's own tools (sync, the Game
    /// Master's views).
    pub fn everything() -> Self {
        Self {
            all: true,
            shown: HashSet::new(),
        }
    }

    pub fn sees_all(&self) -> bool {
        self.all
    }

    /// Whether this reader may see the secret `key` of `lore_entry_id`.
    pub fn sees(&self, lore_entry_id: Uuid, key: &str) -> bool {
        self.all
            || (key != crate::markdown::links::GM_ONLY
                && self.shown.contains(&(lore_entry_id, key.to_owned())))
    }

    /// Whether a stored link, which sits in `secret_key` of
    /// `lore_entry_id` (or in no secret), may be counted for this reader.
    pub fn sees_link(&self, lore_entry_id: Option<Uuid>, secret_key: Option<&str>) -> bool {
        match (lore_entry_id, secret_key) {
            (_, None) => true,
            (Some(entry), Some(key)) => self.sees(entry, key),
            (None, Some(_)) => self.all,
        }
    }

    /// `content` of `lore_entry_id` as this reader may see it.
    pub fn content(&self, lore_entry_id: Uuid, content: &str) -> String {
        if self.all {
            return content.to_string();
        }
        content_for_reader(content, |key| self.sees(lore_entry_id, key))
    }
}

/// The sight of the caller in `world_id`.
pub async fn sight_for(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<SecretSight> {
    let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
    let state = crate::graphql::app_state(ctx)?;
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || SecretSight::for_viewer(&mut conn, &viewer, world_id))
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))
}

/// `content` of `lore_entry_id` as the caller may see it.
pub async fn content_for_caller(
    ctx: &Context<'_>,
    world_id: Uuid,
    lore_entry_id: Uuid,
    content: &str,
) -> GraphQLResult<String> {
    if !content.contains(":::secret") {
        return Ok(content.to_string());
    }
    Ok(sight_for(ctx, world_id)
        .await?
        .content(lore_entry_id, content))
}

#[cfg(test)]
#[path = "lore_secret_leak_tests.rs"]
mod leak_tests;
