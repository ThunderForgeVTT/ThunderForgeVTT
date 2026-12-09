use async_graphql::{Enum, InputObject, Json, MaybeUndefined, SimpleObject};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::db_types::PolicyEffectEnum;
// use crate::models::Policy; // Disabled - Policy table not implemented

use super::{GraphQLUser, GraphQLWorld, GraphQLWorldEvent};

// ========== World & Scene Creation/Update ==========

/// Input for creating a new world
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLCreateWorldInput {
    pub name: String,
    pub description: Option<String>,
    pub game_system_id: Option<String>,
    pub interface_pack_id: Option<String>,
    /// Spec 088 (FR-023): the map the Starting Scene opens on. Left out:
    /// the instance's default, when it has one. `null`: none. An id this
    /// instance does not have is refused before the world is created.
    #[graphql(default)]
    pub base_map_id: MaybeUndefined<async_graphql::ID>,
}

/// Input for creating a new scene
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLCreateSceneInput {
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    #[graphql(name = "type")]
    pub type_: Option<String>,
    pub grid_size: Option<i32>,
    pub grid_type: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub metadata: Option<Json<serde_json::Value>>,
    /// A shipped base map to start the scene from (the same maps
    /// `createWorld` offers). Left out or `null`: a blank scene. An id this
    /// instance does not have is refused before the scene is created.
    pub base_map_id: Option<async_graphql::ID>,
}

/// Input for updating scene properties
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateSceneInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub grid_size: Option<i32>,
    pub grid_type: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub metadata: Option<Json<serde_json::Value>>,
    /// Spec 022 (FR-005/FR-006): GM-authored Markdown source for the
    /// scene's player-facing summary. `Some(_)` (including `Some("")`)
    /// re-renders `summaryRenderedHtml`; `None` leaves the summary
    /// untouched.
    pub summary_markdown: Option<String>,
}

// ========== Walls (Phase 6; door semantics: native canvas authoring FR-017) ==========

/// Door state for a wall segment. "None" means the wall is not a door at
/// all (its blocks_vision/blocks_movement flags always apply). "Open"
/// means the door does not block vision/movement regardless of those
/// flags. "Closed" means the flags apply as stored.
#[derive(Enum, Debug, Copy, Clone, Eq, PartialEq)]
pub enum GraphQLDoorState {
    None,
    Open,
    Closed,
}

impl GraphQLDoorState {
    pub fn as_db_str(self) -> &'static str {
        match self {
            GraphQLDoorState::None => "none",
            GraphQLDoorState::Open => "open",
            GraphQLDoorState::Closed => "closed",
        }
    }

    pub fn from_db_str(value: &str) -> Self {
        match value {
            "open" => GraphQLDoorState::Open,
            "closed" => GraphQLDoorState::Closed,
            _ => GraphQLDoorState::None,
        }
    }
}

/// Input for creating a new wall
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLCreateWallInput {
    pub scene_id: Uuid,
    /// Which level it goes on. Omitted: the scene's entry level.
    pub level_id: Option<Uuid>,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub blocks_vision: Option<bool>,
    pub blocks_movement: Option<bool>,
    pub door_state: Option<GraphQLDoorState>,
    pub metadata: Option<Json<serde_json::Value>>,
}

/// Input for updating wall properties
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateWallInput {
    pub x1: Option<f64>,
    pub y1: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
    pub blocks_vision: Option<bool>,
    pub blocks_movement: Option<bool>,
    pub door_state: Option<GraphQLDoorState>,
    pub metadata: Option<Json<serde_json::Value>>,
}

// ========== Light Sources (native canvas authoring) ==========

/// Input for creating a new light source
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLCreateLightSourceInput {
    pub scene_id: Uuid,
    /// Which level it goes on. Omitted: the scene's entry level.
    pub level_id: Option<Uuid>,
    pub x: f64,
    pub y: f64,
    /// How far the light reaches at all: its dim reach, in world units.
    pub radius: f64,
    /// How far it is bright, in world units; never beyond `radius`. Omitted,
    /// half of `radius` — the look every light had before a light had two
    /// reaches (spec 045 FR-062).
    pub bright_radius: Option<f64>,
    pub intensity: Option<f64>,
    pub color: Option<String>,
    pub attached_token_id: Option<Uuid>,
    pub casts_shadows: Option<bool>,
    pub metadata: Option<Json<serde_json::Value>>,
}

/// Input for updating light source properties
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateLightSourceInput {
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// The dim reach, in world units. A bright reach it would fall inside of
    /// is brought in to meet it.
    pub radius: Option<f64>,
    /// The bright reach, in world units; never beyond the dim reach.
    pub bright_radius: Option<f64>,
    pub intensity: Option<f64>,
    pub color: Option<String>,
    pub attached_token_id: Option<Uuid>,
    pub casts_shadows: Option<bool>,
    pub metadata: Option<Json<serde_json::Value>>,
}

// ========== Shapes (native canvas authoring) ==========

/// Kind of freehand/drawn shape on a scene's canvas (native canvas
/// authoring: stroke, rect, ellipse, line, text).
#[derive(Enum, Debug, Copy, Clone, Eq, PartialEq)]
pub enum GraphQLShapeKind {
    Stroke,
    Rect,
    Ellipse,
    Line,
    Text,
}

impl GraphQLShapeKind {
    pub fn as_db_str(self) -> &'static str {
        match self {
            GraphQLShapeKind::Stroke => "stroke",
            GraphQLShapeKind::Rect => "rect",
            GraphQLShapeKind::Ellipse => "ellipse",
            GraphQLShapeKind::Line => "line",
            GraphQLShapeKind::Text => "text",
        }
    }

    pub fn from_db_str(value: &str) -> Self {
        match value {
            "rect" => GraphQLShapeKind::Rect,
            "ellipse" => GraphQLShapeKind::Ellipse,
            "line" => GraphQLShapeKind::Line,
            "text" => GraphQLShapeKind::Text,
            _ => GraphQLShapeKind::Stroke,
        }
    }
}

/// Input for creating a new shape
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLCreateShapeInput {
    pub scene_id: Uuid,
    /// Which level it goes on. Omitted: the scene's entry level.
    pub level_id: Option<Uuid>,
    pub kind: GraphQLShapeKind,
    pub geometry: Json<serde_json::Value>,
    pub text: Option<String>,
    pub style: Option<Json<serde_json::Value>>,
    pub visible_to_players: Option<bool>,
    pub metadata: Option<Json<serde_json::Value>>,
}

/// Input for updating shape properties
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateShapeInput {
    pub geometry: Option<Json<serde_json::Value>>,
    pub text: Option<String>,
    pub style: Option<Json<serde_json::Value>>,
    pub visible_to_players: Option<bool>,
    pub metadata: Option<Json<serde_json::Value>>,
}

// ========== Player Presence (Phase 4.9.B.3) ==========

/// Player presence data in world/scene
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLPlayerPresence {
    pub player_id: Uuid,
    pub world_id: Uuid,
    pub scene_id: Option<Uuid>,
    pub idle_duration_secs: i32,
}

/// List of players online in a world
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLPlayersOnlineList {
    pub world_id: Uuid,
    pub players: Vec<GraphQLPlayerPresence>,
}

// ========== Policies & Permissions ==========

/// Policy effect (Allow or Deny)
#[derive(Enum, Debug, Copy, Clone, Eq, PartialEq)]
pub enum GraphQLPolicyEffect {
    Allow,
    Deny,
}

impl From<PolicyEffectEnum> for GraphQLPolicyEffect {
    fn from(effect: PolicyEffectEnum) -> Self {
        match effect {
            PolicyEffectEnum::Allow => Self::Allow,
            PolicyEffectEnum::Deny => Self::Deny,
        }
    }
}

/// Access control policy
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLPolicy {
    pub id: Uuid,
    pub effect: GraphQLPolicyEffect,
    pub resources: Vec<String>,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

// impl From<Policy> for GraphQLPolicy {
//     fn from(policy: Policy) -> Self {
//         Self {
//             id: policy.id,
//             effect: policy.effect.into(),
//             resources: policy.resources.into_iter().flatten().collect(),
//             created_by: policy.created_by,
//             updated_by: policy.updated_by,
//             created_at: policy.created_at,
//             updated_at: policy.updated_at,
//         }
//     }
// }

// ========== Placeholder Domain Objects ==========

/// Placeholder for domain objects with minimal metadata
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLPlaceholderDomainObject {
    pub schema_version: String,
    pub status: String,
}

// ========== Data Export (GDPR Compliance) ==========

/// Manifest for exported user data
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLExportManifest {
    pub schema_version: String,
    pub exported_at: DateTime<Utc>,
    pub worlds: i32,
    pub world_events: i32,
    pub policies: i32,
    pub scenes: i32,
    pub actors: i32,
    pub items: i32,
    pub abilities: i32,
    pub lore_entries: i32,
    pub collections: i32,
}

/// Complete user data export payload
///
/// Spec 039 T076 (ADR-011 as amended, schema `v2`): the person's own content
/// comes as JSON in the export's shapes — the same objects the download
/// carries — rather than as a GraphQL type per table, which would be the raw
/// dump ADR-011 rejected wearing a schema.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLExportMyDataPayload {
    pub manifest: GraphQLExportManifest,
    pub user: GraphQLUser,
    pub worlds: Vec<GraphQLWorld>,
    pub world_events: Vec<GraphQLWorldEvent>,
    pub policies: Vec<GraphQLPolicy>,
    pub scenes: Vec<async_graphql::Json<serde_json::Value>>,
    pub actors: Vec<async_graphql::Json<serde_json::Value>>,
    pub items: Vec<async_graphql::Json<serde_json::Value>>,
    pub abilities: Vec<async_graphql::Json<serde_json::Value>>,
    pub lore_entries: Vec<async_graphql::Json<serde_json::Value>>,
    pub collections: Vec<async_graphql::Json<serde_json::Value>>,
    /// What the export does not carry, and why (spec 049 FR-052, FR-053).
    pub withheld: Vec<GraphQLWithheldFromExport>,
    pub asset_packs: Vec<GraphQLPlaceholderDomainObject>,
    pub game_systems: Vec<GraphQLPlaceholderDomainObject>,
}

/// One thing withheld from an export, named so the person can recognise it,
/// with the reason every route out gives for it.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLWithheldFromExport {
    pub kind: String,
    pub id: Uuid,
    pub title: String,
    pub reason: String,
}

/// Result of deleting user data (GDPR deleteMe request)
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLDeleteMyDataPayload {
    pub status: String,
    pub message: String,
    pub worlds_deleted: i64,
    pub world_events_deleted: i64,
    pub policies_deleted: i64,
    pub oauth_links_deleted: i64,
    pub sessions_deleted: i64,
    pub login_challenges_deleted: i64,
    pub oauth_link_challenges_deleted: i64,
    pub users_deleted: i64,
}

/// Result of deleting a world
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLDeleteWorldPayload {
    pub id: Uuid,
    pub status: String,
    pub message: String,
}

// ========== Scene-Scoped Tokens (native canvas authoring) ==========

/// Input for creating a new token on a scene
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLCreateTokenInput {
    /// The new token's id, minted by the client. Omitted, the server mints
    /// one. A client that shows the token before the server answers names it
    /// here, so its optimistic copy and the stored row are one token rather
    /// than two. An id already in use is refused, never overwritten.
    pub token_id: Option<Uuid>,
    pub scene_id: Uuid,
    /// Which level it goes on. Omitted: the scene's entry level.
    pub level_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
    pub x: f64,
    pub y: f64,
    pub rotation: Option<f64>,
    pub scale: Option<f64>,
    pub metadata: Option<Json<serde_json::Value>>,
    /// `character`, `npc`, `vehicle` or `object`. Omitted means `character`.
    ///
    /// An unrecognised value is rejected rather than stored: the column feeds
    /// the renderer, and a kind nothing can draw would put an invisible or
    /// mislabelled token on somebody's battle map.
    pub token_type: Option<String>,
    /// Spec 046 FR-016: whether the token is its actor (`true`) or an
    /// unlinked copy holding its own hit points (`false`). Omitted, the
    /// server decides from the actor: a character or a unique NPC is linked,
    /// any other NPC is a copy, and a token with no actor is a marker.
    pub linked: Option<bool>,
}

/// Input for updating an existing token's position/properties
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateTokenInput {
    pub actor_id: Option<Uuid>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub rotation: Option<f64>,
    pub scale: Option<f64>,
    pub metadata: Option<Json<serde_json::Value>>,
    pub owner_user_id: Option<Uuid>,
    pub is_primary: Option<bool>,
    /// `MaybeUndefined` rather than `Option`, because omitting the field
    /// and sending an explicit `null` have to mean different things here:
    /// "leave the art alone" and "remove the art". A plain `Option`
    /// collapses both to `None`, which made a GM's only way to undo token
    /// art be replacing it with different art.
    pub photo_url: MaybeUndefined<String>,
    /// Reclassify a placed token. Omitted leaves the kind alone.
    pub token_type: Option<String>,
}

// ========== Fog of War Management ==========

/// Input for updating fog of war mask
#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateFogMaskInput {
    pub scene_id: Uuid,
    /// Which level it goes on. Omitted: the scene's entry level.
    pub level_id: Option<Uuid>,
    pub bitmap_data_base64: String,
    pub width: i32,
    pub height: i32,
}

// ========== Campaign & Invite Management (Phase 4.10) ==========
//
// The actual invite/membership input and response types are defined in
// mutations_invites.rs (GenerateInviteCodeInput, JoinWorldInput,
// UpdateMemberRoleInput, WorldInvitePayload, WorldMembershipPayload) — the
// GraphQL*-prefixed versions once here were an orphaned earlier draft,
// never wired into any resolver, and have been removed.

/// Spec 032 (FR-010): a world's chosen interface pack.
///
/// `interfacePackId` is **nullable**, unlike `UpdateWorldGameSystemInput`'s
/// required id. Clearing the binding is a real thing a Game Master may want:
/// it means "the default", and after this feature the default has a name to
/// show for it rather than reading as an empty value.
#[derive(async_graphql::InputObject, Debug, Clone)]
pub struct UpdateWorldInterfacePackInput {
    pub world_id: uuid::Uuid,
    pub interface_pack_id: Option<String>,
}
