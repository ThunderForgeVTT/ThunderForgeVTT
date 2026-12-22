//! Phase 4.9.Z Step 1: Core GraphQL Entity Types
//!
//! This module contains the GraphQL object type definitions for core entities:
//! - GraphQLUser (identity)
//! - GraphQLWorld (world/session container)
//! - GraphQLWorldEvent (change log entry)
//!
//! These types are foundational and referenced by queries/mutations throughout.

use crate::models::{User, World, WorldEvent};
use async_graphql::Json;
use async_graphql::SimpleObject;
use chrono::NaiveDateTime;

// ============================================================================
// User Entity
// ============================================================================

#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLUser {
    pub id: uuid::Uuid,
    pub username: String,
    pub email: String,
    pub role: String,
    pub is_admin: bool,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

impl From<User> for GraphQLUser {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            username: user.username,
            email: user.email,
            role: if user.is_admin {
                "admin".to_string()
            } else {
                "user".to_string()
            },
            is_admin: user.is_admin,
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

// ============================================================================
// World Container
// ============================================================================

#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct GraphQLWorld {
    pub id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub game_system_id: Option<String>,
    pub interface_pack_id: Option<String>,
    pub scenes: Vec<String>,
    pub actors: Vec<String>,
    pub tokens: Vec<String>,
    pub events: Vec<String>,
    pub game_system: Option<String>,
    pub interface_pack: Option<String>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
    /// The Game Master's own notes, served only to whoever runs the world:
    /// see the `session_notes` resolver below (spec 105, FR-018).
    #[graphql(skip)]
    pub session_notes: Option<String>,
    /// Spec 105 (FR-018): what the Game Master writes for players about last
    /// time. Every member reads it.
    pub players_recap: Option<String>,
    pub players_recap_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Spec 105 (FR-035): whether a shared link unfurls as the world's card.
    pub link_previews: bool,
    /// Spec 017 (FR-007): gates the Actor Selection screen's "create your
    /// own character" option. GM-controlled, defaults to false.
    pub allow_player_created_actors: bool,
    /// Spec 020 (FR-003): when true, Genie Session Resource holdings
    /// carry over into the next session instead of resetting to 0.
    pub genie_resource_carryover_enabled: bool,
    /// Spec 022 (FR-014/FR-015): GM-controlled default grid type
    /// ("square" | "hex" | "gridless") applied to a newly created scene
    /// when its own `gridType` isn't explicitly set.
    pub default_scene_grid_type: String,
    /// Spec 022 (FR-002a/FR-002b, ADR-046): the world's server-authoritative
    /// currently-launched scene for Play. `None` = nothing launched yet.
    pub active_scene_id: Option<uuid::Uuid>,
    /// Spec 046 FR-006: a hit on an NPC the Game Master runs is applied
    /// without an offer. Off by default; an encounter may override it.
    pub auto_apply_npc_damage: bool,
    /// Spec 044 FR-030a: players may change their own character's art. On
    /// by default.
    pub allow_player_actor_art: bool,
}

impl From<World> for GraphQLWorld {
    fn from(world: World) -> Self {
        Self {
            id: world.id,
            name: world.name,
            description: world.description,
            game_system_id: world.game_system_id,
            interface_pack_id: world.interface_pack_id,
            scenes: Vec::new(),
            actors: Vec::new(),
            tokens: Vec::new(),
            events: Vec::new(),
            game_system: None,
            interface_pack: None,
            created_by: world.created_by,
            updated_by: world.updated_by,
            created_at: world.created_at,
            updated_at: world.updated_at,
            session_notes: world.session_notes,
            players_recap: world.players_recap,
            players_recap_updated_at: world.players_recap_updated_at,
            link_previews: world.link_previews,
            allow_player_created_actors: world.allow_player_created_actors,
            genie_resource_carryover_enabled: world.genie_resource_carryover_enabled,
            default_scene_grid_type: world.default_scene_grid_type,
            active_scene_id: world.active_scene_id,
            auto_apply_npc_damage: world.auto_apply_npc_damage,
            allow_player_actor_art: world.allow_player_actor_art,
        }
    }
}

#[async_graphql::ComplexObject]
impl GraphQLWorld {
    /// Spec 126 (R7b): how a critical hit's damage is computed here, and
    /// whether that is the system's default. Null when the world's system
    /// declares no critical hits.
    async fn critical_damage(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<crate::graphql::mutations_attacks::CriticalDamageSetting>>
    {
        let state = crate::graphql::app_state(ctx)?;
        crate::auth::viewer::viewer_for(ctx, self.id).await?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
        crate::graphql::mutations_attacks::critical_damage_of_pg(
            &mut conn,
            &state.directories.systems_dir,
            self.id,
        )
        .await
        .map_err(|_| async_graphql::Error::new("Failed to read the critical damage setting"))
    }

    /// Spec 126 (R7): whether players roll their own characters' saves.
    /// Off unless the Game Master switches it on.
    async fn players_roll_saves(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<bool> {
        let state = crate::graphql::app_state(ctx)?;
        crate::auth::viewer::viewer_for(ctx, self.id).await?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
        sqlx::query_scalar!(
            "SELECT players_roll_saves FROM worlds WHERE id = $1",
            self.id
        )
        .fetch_optional(&mut *conn)
        .await
        .map(|v| v.unwrap_or(false))
        .map_err(|_| async_graphql::Error::new("Failed to read who rolls saves"))
    }

    /// Spec 107 (FR-027): what this world lets assistants do. Members see
    /// what is allowed; who changed it last only those who run the world.
    async fn assistant_capabilities(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<crate::graphql::assistants::WorldAssistantCapabilities> {
        let state = crate::graphql::app_state(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, self.id).await?;
        let runs = crate::auth::world_membership::is_dm_of_world(
            state,
            viewer.user_id,
            viewer.is_admin,
            self.id,
        )
        .await?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
        crate::graphql::assistants::capabilities_for_pg(&mut conn, self.id, runs)
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()))
    }

    /// The Game Master's own session notes (spec 105, FR-018): `null` for
    /// anyone who does not run the world, and for a Game Master seeing it as
    /// a player. Players read `playersRecap`.
    async fn session_notes(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<String>> {
        let state = crate::graphql::app_state(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, self.id).await?;
        let runs = crate::auth::world_membership::is_dm_of_world(
            state,
            viewer.user_id,
            viewer.is_admin,
            self.id,
        )
        .await?;
        Ok(if runs {
            self.session_notes.clone()
        } else {
            None
        })
    }

    /// Spec 105 (FR-018): the players' recap as HTML, its links resolved for
    /// this reader, so a link to something they may not see reads as text.
    async fn players_recap_html(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<Option<String>> {
        match &self.players_recap {
            Some(recap) => Ok(Some(
                crate::graphql::queries::lore::render_lore_content(
                    ctx,
                    self.id,
                    recap,
                    crate::graphql::queries::lore::LinksFrom::GameMaster,
                    false,
                )
                .await?,
            )),
            None => Ok(None),
        }
    }

    /// Spec 105 (FR-030): the world's icon, header, background and map.
    async fn images(
        &self,
        ctx: &async_graphql::Context<'_>,
    ) -> async_graphql::Result<crate::graphql::mutations_world_images::GraphQLWorldImages> {
        let state = crate::graphql::app_state(ctx)?;
        crate::graphql::mutations_world_images::world_images_of(state, self.id).await
    }
}

/// One entry in `myWorldsWithRole` (Welcome page hub): a world the caller
/// owns or is an accepted member of, paired with their role in it. `role`
/// is the raw `world_members` string (see `thunderforge_authz::Role::as_stored`)
/// — the frontend collapses Owner/GM to a single "Game Master" badge,
/// matching this app's DM = Owner-or-GM convention (spec 010), and names a
/// Trusted Player and a Player as what they are.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLMyWorldEntry {
    pub world: GraphQLWorld,
    pub role: String,
}

// ============================================================================
// World Event (Change Log Entry)
// ============================================================================

#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLWorldEvent {
    pub id: i64,
    pub world_id: uuid::Uuid,
    pub event_code: i32,
    pub token_event: Option<Json<serde_json::Value>>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub schema_version: i32,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

impl From<WorldEvent> for GraphQLWorldEvent {
    fn from(event: WorldEvent) -> Self {
        Self {
            id: event.id,
            world_id: event.world_id,
            event_code: event.event_code,
            token_event: event.token_event.map(Json),
            created_by: event.created_by,
            updated_by: event.updated_by,
            schema_version: event.schema_version,
            created_at: event.created_at,
            updated_at: event.updated_at,
        }
    }
}

// ============================================================================
// ============================================================================
// The content permission ladder
// ============================================================================

// Named for actors because spec 010 introduced it there, but it is the ladder
// for every permissioned content type — items, lore and abilities all resolve
// against it. It lives at the root rather than in `types_actors.rs` for that
// reason: three of its four callers are not about actors at all.
/// Effective permission level a caller holds on one actor. `Owner` is
/// always implicit for the world's DM (Owner/GM role) regardless of any
/// explicit `world_actor_permissions` row (spec 010 FR-017).
#[derive(async_graphql::Enum, Copy, Clone, Eq, PartialEq, Debug)]
pub enum ActorPermissionLevel {
    Viewer,
    Editor,
    Owner,
}

impl ActorPermissionLevel {
    pub fn as_db_str(self) -> &'static str {
        match self {
            ActorPermissionLevel::Viewer => "Viewer",
            ActorPermissionLevel::Editor => "Editor",
            ActorPermissionLevel::Owner => "Owner",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "Viewer" => Some(ActorPermissionLevel::Viewer),
            "Editor" => Some(ActorPermissionLevel::Editor),
            "Owner" => Some(ActorPermissionLevel::Owner),
            _ => None,
        }
    }

    /// Ordering for "at least X" checks — Viewer < Editor < Owner.
    pub fn rank(self) -> u8 {
        match self {
            ActorPermissionLevel::Viewer => 0,
            ActorPermissionLevel::Editor => 1,
            ActorPermissionLevel::Owner => 2,
        }
    }
}

#[path = "types_actors.rs"]
pub mod types_actors;
pub use types_actors::*;

#[path = "types_items.rs"]
pub mod types_items;
pub use types_items::*;

#[path = "types_lore.rs"]
pub mod types_lore;
pub use types_lore::*;

#[path = "types_moderation.rs"]
pub mod types_moderation;
pub use types_moderation::*;

#[path = "types_dice.rs"]
pub mod types_dice;
pub use types_dice::*;

// Spec 081: a roll as one member of the table may see it.
#[path = "types_rolls.rs"]
pub mod types_rolls;
pub use types_rolls::*;

#[path = "types_abilities.rs"]
pub mod types_abilities;
pub use types_abilities::*;

// Spec 046: attacks, offers and what an ability or item is as an attack.
#[path = "types_attacks.rs"]
pub mod types_attacks;
