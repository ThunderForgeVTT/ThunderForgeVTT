//! `actorsGallery(worldId)` (spec 132): every actor a viewer may see, with
//! what its card and the filters need, in a fixed number of queries.
//!
//! The per-actor resolvers on `WorldActor` answer the same questions one
//! actor at a time; a world with 200 actors would ask them 200 times.

use async_graphql::{Context, Enum, Object, SimpleObject};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::Value;
use thunderforge_pack_system_spec::actor_summary::{SummaryFact, SystemActorSummary};
use uuid::Uuid;

use crate::actor_affiliations::{ActorAffiliation, Belonging, belonging_pg};
use crate::auth::npc_visibility::{Visibility, retain_visible_sync_pg};
use crate::auth::viewer::Viewer;
use crate::graphql::types::ActorPermissionLevel;
use crate::graphql::*;
use crate::mcp::directive::mcp;
use crate::state::AppState;
use crate::world_system_settings::{manifest_of_system, system_of_world_pg};

/// A fact about an actor that a game system writes on its sheet.
#[derive(Enum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActorSummaryKey {
    Level,
    Class,
    Race,
    Type,
}

/// A fact this world's game system has, under the system's own name for it.
#[derive(SimpleObject, Clone, PartialEq, Debug)]
pub struct ActorSummaryField {
    pub key: ActorSummaryKey,
    pub label: String,
}

/// The player an actor belongs to.
#[derive(SimpleObject, Clone, PartialEq, Debug)]
pub struct GalleryPlayer {
    pub member_id: Uuid,
    pub user_id: Uuid,
    pub username: String,
}

#[derive(SimpleObject, Clone, PartialEq, Debug)]
pub struct GalleryActor {
    pub actor_id: Uuid,
    pub label: String,
    pub description: Option<String>,
    pub is_npc: bool,
    pub actor_type: String,
    pub is_unique: bool,
    /// Whether players can see it. Null for players.
    pub visible_to_players: Option<bool>,
    /// Unassigned, and players may pick it. False when assigned.
    pub offered: bool,
    /// Who plays it. Null when unassigned, or an NPC.
    pub player: Option<GalleryPlayer>,
    pub may_edit: bool,
    pub may_change_imagery: bool,
    /// When the actor or its sheet last changed.
    pub changed_at: DateTime<Utc>,
    pub level: Option<i32>,
    pub classes: Vec<String>,
    pub race: Option<String>,
    pub creature_type: Option<String>,
    /// Null when none is set, and when it is a lore entry you may not read.
    pub home_town: Option<ActorAffiliation>,
    /// Null when none is set, and when it is a lore entry you may not read.
    pub faction: Option<ActorAffiliation>,
}

/// A world's actors, and what they can be told apart by.
#[derive(SimpleObject, Clone, Debug)]
pub struct ActorsGallery {
    /// The facts this world's game system has, in its own words.
    pub fields: Vec<ActorSummaryField>,
    pub actors: Vec<GalleryActor>,
}

/// One actor with everything the gallery reads of it.
struct Row {
    id: Uuid,
    owned_by: Uuid,
    label: String,
    description: Option<String>,
    is_npc: bool,
    actor_type: String,
    is_unique: bool,
    visible_to_players: bool,
    available_for_claim: bool,
    art_locked: bool,
    updated_at: NaiveDateTime,
    sheet_updated_at: Option<NaiveDateTime>,
    ability_data: Option<Value>,
    resource_data: Option<Value>,
    proficiency_data: Option<Value>,
    trait_data: Option<Value>,
    spell_data: Option<Value>,
    member_id: Option<Uuid>,
    player_id: Option<Uuid>,
    username: Option<String>,
    level: Option<String>,
    granted_by_claim: Option<bool>,
    allow_player_actor_art: bool,
}

impl Row {
    fn slot(&self, column: &str) -> Option<&Value> {
        match column {
            "ability_data" => self.ability_data.as_ref(),
            "resource_data" => self.resource_data.as_ref(),
            "proficiency_data" => self.proficiency_data.as_ref(),
            "trait_data" => self.trait_data.as_ref(),
            "spell_data" => self.spell_data.as_ref(),
            _ => None,
        }
    }

    fn texts(&self, fact: Option<&SummaryFact>) -> Vec<String> {
        fact.map(|fact| fact.texts(|column| self.slot(column)))
            .unwrap_or_default()
    }

    /// The caller's level on this actor, as
    /// `auth::actor_permissions::effective_actor_permission` resolves it.
    fn level(&self, runs_world: bool) -> ActorPermissionLevel {
        if runs_world {
            return ActorPermissionLevel::Owner;
        }
        self.level
            .as_deref()
            .and_then(ActorPermissionLevel::from_db_str)
            .unwrap_or(ActorPermissionLevel::Viewer)
    }

    /// `auth::actor_imagery::may_change_actor_imagery`, from the loaded row.
    fn may_change_imagery(&self, viewer: Viewer, level: ActorPermissionLevel) -> bool {
        let by_hand = level.rank() >= ActorPermissionLevel::Owner.rank()
            || (level.rank() >= ActorPermissionLevel::Editor.rank()
                && self.granted_by_claim != Some(true));
        let holds = self.player_id == Some(viewer.user_id);
        by_hand || (holds && !self.art_locked && self.allow_player_actor_art)
    }

    fn into_card(
        self,
        viewer: Viewer,
        runs_world: bool,
        summary: &SystemActorSummary,
        belonging: Belonging,
    ) -> GalleryActor {
        let level = self.level(runs_world);
        let first = |fact| self.texts(fact).into_iter().next();
        GalleryActor {
            may_edit: level.rank() >= ActorPermissionLevel::Editor.rank(),
            may_change_imagery: self.may_change_imagery(viewer, level),
            level: summary
                .level
                .as_ref()
                .and_then(|fact| fact.number(|column| self.slot(column))),
            classes: self.texts(summary.class.as_ref()),
            race: first(summary.race.as_ref()),
            creature_type: first(summary.creature_type.as_ref()),
            home_town: belonging.home_town,
            faction: belonging.faction,
            changed_at: self
                .sheet_updated_at
                .map_or(self.updated_at, |sheet| sheet.max(self.updated_at))
                .and_utc(),
            offered: !self.is_npc && self.member_id.is_none() && self.available_for_claim,
            player: match (self.is_npc, self.member_id, self.player_id, self.username) {
                (false, Some(member_id), Some(user_id), Some(username)) => Some(GalleryPlayer {
                    member_id,
                    user_id,
                    username,
                }),
                _ => None,
            },
            visible_to_players: runs_world.then_some(self.visible_to_players),
            actor_id: self.id,
            label: self.label,
            description: self.description,
            is_npc: self.is_npc,
            actor_type: self.actor_type,
            is_unique: self.is_unique,
        }
    }
}

fn fields_of(summary: &SystemActorSummary) -> Vec<ActorSummaryField> {
    [
        (ActorSummaryKey::Level, &summary.level),
        (ActorSummaryKey::Class, &summary.class),
        (ActorSummaryKey::Race, &summary.race),
        (ActorSummaryKey::Type, &summary.creature_type),
    ]
    .into_iter()
    .filter_map(|(key, fact)| {
        fact.as_ref().map(|fact| ActorSummaryField {
            key,
            label: fact.label.clone(),
        })
    })
    .collect()
}

/// Testable core of `actorsGallery`.
pub async fn actors_gallery_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<ActorsGallery> {
    // 🔐 SECURITY: the same rules, in the same order, as `worldActors`.
    require_visible_world(state, viewer.user_id, viewer.is_admin, world_id).await?;

    let failed = |_: sqlx::Error| Error::new("Failed to load the world's actors");
    let mut conn = crate::db::acquire(&state.pg).await.map_err(failed)?;

    let system_id = system_of_world_pg(&mut conn, world_id)
        .await
        .map_err(failed)?;
    let rows = sqlx::query_as!(
        Row,
        r#"SELECT a.id, a.owned_by, a.label, a.description, a.is_npc, a.actor_type, a.is_unique,
                  a.visible_to_players, a.available_for_claim, a.art_locked, a.updated_at,
                  s.updated_at AS "sheet_updated_at?", s.ability_data, s.resource_data,
                  s.proficiency_data, s.trait_data, s.spell_data,
                  m.id AS "member_id?", m.user_id AS "player_id?", u.username AS "username?",
                  p.level AS "level?", p.granted_by_claim AS "granted_by_claim?",
                  w.allow_player_actor_art
           FROM world_actors a
           JOIN worlds w ON w.id = a.world_id
           LEFT JOIN world_actor_system_data s
                  ON s.actor_id = a.id AND s.game_system_id = w.game_system_id
           LEFT JOIN world_actor_claims c ON c.actor_id = a.id
           LEFT JOIN world_members m ON m.id = c.world_member_id
           LEFT JOIN users u ON u.id = m.user_id
           LEFT JOIN world_actor_permissions p ON p.actor_id = a.id AND p.user_id = $2
           WHERE a.world_id = $1 AND a.actor_type IN ('character', 'npc')
           ORDER BY a.created_at, a.id"#,
        world_id,
        viewer.user_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(failed)?;

    let rows = retain_visible_sync_pg(&mut conn, viewer, world_id, rows, |row| Visibility {
        id: row.id,
        owned_by: row.owned_by,
        is_npc: row.is_npc,
        visible_to_players: row.visible_to_players,
    })
    .await
    .map_err(failed)?;
    let rows = retain_unmoderated(&mut conn, rows).await?;
    let runs_world = viewer.runs_world_pg(&mut conn, world_id).await;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut belonging = belonging_pg(&mut conn, viewer, world_id, &ids)
        .await
        .map_err(failed)?;
    drop(conn);

    let summary = system_id
        .and_then(|id| manifest_of_system(&state.directories.systems_dir, &id))
        .map(|manifest| SystemActorSummary::from_manifest(&manifest))
        .unwrap_or_default();
    Ok(ActorsGallery {
        fields: fields_of(&summary),
        actors: rows
            .into_iter()
            .map(|row| {
                let belongs = belonging.remove(&row.id).unwrap_or_default();
                row.into_card(viewer, runs_world, &summary, belongs)
            })
            .collect(),
    })
}

/// Without the actors moderation has taken down.
async fn retain_unmoderated(
    conn: &mut sqlx::PgConnection,
    rows: Vec<Row>,
) -> GraphQLResult<Vec<Row>> {
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let taken_down = crate::moderation::taken_down_among_pg(conn, "world_actor", &ids)
        .await
        .map_err(|_| Error::new("Failed to load moderation status"))?;
    Ok(rows
        .into_iter()
        .filter(|row| !taken_down.contains(&row.id))
        .collect())
}

#[derive(Default)]
pub struct ActorsGalleryQuery;

#[Object]
impl ActorsGalleryQuery {
    /// Every player character and NPC of a world that you may see: who plays
    /// it, whether players are offered it, and its level, class, race and
    /// type where the world's game system has them.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn actors_gallery(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<ActorsGallery> {
        let state = app_state(ctx)?;
        authenticated_user(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        actors_gallery_impl(state, viewer, world_id).await
    }
}

#[cfg(test)]
#[path = "actors_gallery_tests.rs"]
mod tests;
