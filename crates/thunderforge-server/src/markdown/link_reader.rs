//! Whose eyes a link is resolved or read with (spec 105 R8, spec 106 US7):
//! what of a world's hidden things one reader may see. Apart from
//! `links.rs` for length; `links.rs` re-exports it.

use std::collections::HashSet;

use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::markdown::links::LinkTarget;
use crate::schema::{
    scenes, world_abilities, world_actors, world_items, world_lore_entries, world_lore_permissions,
    world_objectives, world_reveals,
};

/// Built once per read, not per link.
#[derive(Debug, Clone, Default)]
pub struct LinkReader {
    runs_world: bool,
    /// Hidden lore entries shown to them or granted to them outright.
    lore: HashSet<Uuid>,
    /// Hidden NPCs shown to them.
    actors: HashSet<Uuid>,
    /// Objectives shown to the party or to a character they hold. Every
    /// objective is hidden until shown (spec 106 FR-007).
    objectives: HashSet<Uuid>,
    /// Spec 108: secrets inside lore shown to them, as `(entry, key)`.
    secrets: HashSet<(Uuid, String)>,
}

impl LinkReader {
    /// Someone who runs the world sees everything in it.
    pub fn game_master() -> Self {
        LinkReader {
            runs_world: true,
            ..Default::default()
        }
    }

    /// What every member sees: nothing hidden.
    pub fn public() -> Self {
        LinkReader::default()
    }

    /// `viewer`'s view of `world_id`.
    pub fn for_viewer(
        conn: &mut PgConnection,
        viewer: Viewer,
        world_id: Uuid,
    ) -> QueryResult<Self> {
        if viewer.runs_world(conn, world_id) {
            return Ok(LinkReader::game_master());
        }
        let held: Vec<Uuid> =
            crate::auth::npc_visibility::held_in_world(conn, viewer.user_id, world_id)?
                .into_iter()
                .collect();
        let shown = world_reveals::table
            .filter(world_reveals::world_id.eq(world_id))
            // Spec 108: a secret shown is not its entry shown.
            .filter(world_reveals::target_kind.ne(crate::auth::reveals::LORE_SECRET))
            .filter(
                world_reveals::to_actor_id
                    .is_null()
                    .or(world_reveals::to_actor_id.eq_any(held.clone())),
            )
            .select((
                world_reveals::target_actor_id,
                world_reveals::target_lore_entry_id,
                world_reveals::target_objective_id,
            ))
            .load::<(Option<Uuid>, Option<Uuid>, Option<Uuid>)>(conn)?;
        let mut reader = LinkReader::public();
        reader.secrets = crate::auth::reveals::revealed_secrets(
            conn,
            world_id,
            &held.iter().copied().collect(),
        )?;
        for (actor, lore, objective) in shown {
            reader.actors.extend(actor);
            reader.lore.extend(lore);
            reader.objectives.extend(objective);
        }
        reader.lore.extend(
            world_lore_permissions::table
                .inner_join(world_lore_entries::table)
                .filter(world_lore_permissions::world_member_user_id.eq(viewer.user_id))
                .filter(world_lore_entries::world_id.eq(world_id))
                .select(world_lore_permissions::lore_entry_id)
                .load::<Uuid>(conn)?,
        );
        Ok(reader)
    }

    /// [`LinkReader::for_viewer`] through sqlx (spec 109).
    pub async fn for_viewer_pg(
        conn: &mut sqlx::PgConnection,
        viewer: Viewer,
        world_id: Uuid,
    ) -> Result<Self, sqlx::Error> {
        if viewer.runs_world_pg(conn, world_id).await {
            return Ok(LinkReader::game_master());
        }
        let held =
            crate::auth::npc_visibility::held_in_world_pg(conn, viewer.user_id, world_id).await?;
        let held_ids: Vec<Uuid> = held.iter().copied().collect();
        let shown = sqlx::query!(
            "SELECT target_actor_id, target_lore_entry_id, target_objective_id
             FROM world_reveals
             WHERE world_id = $1
               AND target_kind <> $2
               AND (to_actor_id IS NULL OR to_actor_id = ANY($3))",
            world_id,
            // Spec 108: a secret shown is not its entry shown.
            crate::auth::reveals::LORE_SECRET,
            &held_ids,
        )
        .fetch_all(&mut *conn)
        .await?;
        let mut reader = LinkReader::public();
        reader.secrets = crate::auth::reveals::revealed_secrets_pg(conn, world_id, &held).await?;
        for row in shown {
            reader.actors.extend(row.target_actor_id);
            reader.lore.extend(row.target_lore_entry_id);
            reader.objectives.extend(row.target_objective_id);
        }
        reader.lore.extend(
            sqlx::query_scalar!(
                "SELECT p.lore_entry_id FROM world_lore_permissions p
                 INNER JOIN world_lore_entries e ON e.id = p.lore_entry_id
                 WHERE p.world_member_user_id = $1 AND e.world_id = $2",
                viewer.user_id,
                world_id,
            )
            .fetch_all(&mut *conn)
            .await?,
        );
        Ok(reader)
    }

    pub fn runs_world(&self) -> bool {
        self.runs_world
    }

    /// Spec 108 (R4): whether a link stored from `source_lore_entry_id`
    /// inside `secret_key` may be counted for this reader.
    pub fn sees_link_in(
        &self,
        source_lore_entry_id: Option<Uuid>,
        secret_key: Option<&str>,
    ) -> bool {
        match (source_lore_entry_id, secret_key) {
            (_, None) => true,
            _ if self.runs_world => true,
            (Some(entry), Some(key)) => {
                key != crate::markdown::links::GM_ONLY
                    && self.secrets.contains(&(entry, key.to_owned()))
            }
            (None, Some(_)) => false,
        }
    }

    pub(crate) fn sees_lore(&self, id: Uuid, hidden: bool) -> bool {
        self.runs_world || !hidden || self.lore.contains(&id)
    }

    pub(crate) fn sees_actor(&self, id: Uuid, is_npc: bool, visible_to_players: bool) -> bool {
        self.runs_world || !is_npc || visible_to_players || self.actors.contains(&id)
    }

    pub(crate) fn sees_ability(&self, gm_only: bool) -> bool {
        self.runs_world || !gm_only
    }

    pub(crate) fn sees_scene(&self, hidden: bool) -> bool {
        self.runs_world || !hidden
    }

    pub(crate) fn sees_objective(&self, id: Uuid) -> bool {
        self.runs_world || self.objectives.contains(&id)
    }

    /// Whether this reader may see `target`; `None` when it no longer exists.
    pub fn sees(&self, conn: &mut PgConnection, target: LinkTarget) -> QueryResult<Option<bool>> {
        Ok(match target {
            LinkTarget::LoreEntry(id) => world_lore_entries::table
                .find(id)
                .select(world_lore_entries::hidden)
                .first::<bool>(conn)
                .optional()?
                .map(|hidden| self.sees_lore(id, hidden)),
            LinkTarget::Actor(id) => world_actors::table
                .find(id)
                .select((world_actors::is_npc, world_actors::visible_to_players))
                .first::<(bool, bool)>(conn)
                .optional()?
                .map(|(npc, visible)| self.sees_actor(id, npc, visible)),
            LinkTarget::Item(id) => {
                diesel::select(diesel::dsl::exists(world_items::table.find(id)))
                    .get_result::<bool>(conn)
                    .map(|exists| exists.then_some(true))?
            }
            LinkTarget::Ability(id) => world_abilities::table
                .find(id)
                .select(world_abilities::gm_only)
                .first::<bool>(conn)
                .optional()?
                .map(|gm_only| self.sees_ability(gm_only)),
            LinkTarget::Scene(id) => scenes::table
                .find(id)
                .select(scenes::hidden)
                .first::<bool>(conn)
                .optional()?
                .map(|hidden| self.sees_scene(hidden)),
            LinkTarget::Objective(id) => {
                diesel::select(diesel::dsl::exists(world_objectives::table.find(id)))
                    .get_result::<bool>(conn)?
                    .then(|| self.sees_objective(id))
            }
        })
    }

    /// [`LinkReader::sees`] through sqlx (spec 109).
    pub async fn sees_pg(
        &self,
        conn: &mut sqlx::PgConnection,
        target: LinkTarget,
    ) -> Result<Option<bool>, sqlx::Error> {
        Ok(match target {
            LinkTarget::LoreEntry(id) => {
                sqlx::query_scalar!("SELECT hidden FROM world_lore_entries WHERE id = $1", id)
                    .fetch_optional(&mut *conn)
                    .await?
                    .map(|hidden| self.sees_lore(id, hidden))
            }
            LinkTarget::Actor(id) => sqlx::query!(
                "SELECT is_npc, visible_to_players FROM world_actors WHERE id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
            .map(|row| self.sees_actor(id, row.is_npc, row.visible_to_players)),
            LinkTarget::Item(id) => sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM world_items WHERE id = $1) AS "found!""#,
                id
            )
            .fetch_one(&mut *conn)
            .await?
            .then_some(true),
            LinkTarget::Ability(id) => {
                sqlx::query_scalar!("SELECT gm_only FROM world_abilities WHERE id = $1", id)
                    .fetch_optional(&mut *conn)
                    .await?
                    .map(|gm_only| self.sees_ability(gm_only))
            }
            LinkTarget::Scene(id) => {
                sqlx::query_scalar!("SELECT hidden FROM scenes WHERE scene_id = $1", id)
                    .fetch_optional(&mut *conn)
                    .await?
                    .map(|hidden| self.sees_scene(hidden))
            }
            LinkTarget::Objective(id) => sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM world_objectives WHERE id = $1) AS "found!""#,
                id
            )
            .fetch_one(&mut *conn)
            .await?
            .then(|| self.sees_objective(id)),
        })
    }
}
