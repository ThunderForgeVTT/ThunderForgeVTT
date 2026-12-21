use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminBootstrapSetup {
    pub id: i32,
    pub setup_completed_at: Option<chrono::NaiveDateTime>,
    pub admin_code_hash: Option<String>,
    pub admin_code_generated_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminBootstrapOAuthSession {
    pub id: uuid::Uuid,
    pub provider_id: uuid::Uuid,
    pub oauth_provider_key: String,
    pub oauth_client_id: String,
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub desired_username: Option<String>,
    pub return_to: Option<String>,
    pub expires_at: chrono::NaiveDateTime,
    pub consumed_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
    /// Spec 039 FR-041: the operator statement version acknowledged before
    /// the provider round trip. `None` only on sessions started before it was
    /// asked for; the callback refuses those.
    pub operator_terms_version_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSystem {
    pub id: uuid::Uuid,
    pub slug: String,
    pub title: String,
    pub manifest_url: String,
    pub version: String,
    pub installed_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: uuid::Uuid,
    pub username: String,
    pub email: String,
    pub is_admin: bool,
    pub password_hash: String,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    pub two_factor_enabled: bool,
    pub two_factor_secret_encrypted: Option<String>,
    pub two_factor_confirmed_at: Option<chrono::NaiveDateTime>,
    pub two_factor_admin_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSecuritySetting {
    pub id: i32,
    pub two_factor_required_for_all_users: bool,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 035 / ADR-072: the instance's admission policy. A singleton at `id = 1`,
/// exactly like `AuthSecuritySetting` above.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceAccessSetting {
    pub id: i32,
    pub access_policy: String,
    pub updated_by: Option<uuid::Uuid>,
    pub updated_at: chrono::NaiveDateTime,
}

/// An operator-issued grant admitting a person **with no account** to the
/// application. Distinct from `WorldInvite`, which admits an existing user to
/// one world's table — see spec 035's Key Entities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceInvitation {
    pub id: uuid::Uuid,
    pub invite_code: String,
    pub max_uses: i32,
    pub used_count: i32,
    pub expires_at: Option<chrono::NaiveDateTime>,
    pub note: Option<String>,
    pub revoked: bool,
    pub created_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewInstanceInvitation {
    pub id: uuid::Uuid,
    pub invite_code: String,
    pub max_uses: i32,
    pub expires_at: Option<chrono::NaiveDateTime>,
    pub note: Option<String>,
    pub created_by: uuid::Uuid,
}

/// One account admitted by one invitation. A row rather than a `redeemed_by`
/// column because `max_uses` may exceed 1 and FR-018 wants every redeemer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceInvitationRedemption {
    pub id: uuid::Uuid,
    pub invitation_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub route: String,
    pub redeemed_at: chrono::NaiveDateTime,
}

/// Append-only. Note there is no email or identifier field, and none may be
/// added: FR-012 forbids recording what a refused caller submitted, and a
/// struct that cannot express the violation is easier to keep honest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceAccessEvent {
    pub id: uuid::Uuid,
    pub event_type: String,
    pub occurred_at: chrono::NaiveDateTime,
    pub actor_user_id: Option<uuid::Uuid>,
    pub previous_policy: Option<String>,
    pub new_policy: Option<String>,
    pub attempted_route: Option<String>,
    pub policy_at_attempt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginTwoFactorChallenge {
    pub id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub expires_at: chrono::NaiveDateTime,
    pub consumed_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewLoginTwoFactorChallenge {
    pub id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub expires_at: chrono::NaiveDateTime,
    pub consumed_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewUserRecoveryCode {
    pub id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub code_hash: String,
    pub used_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthProvider {
    pub id: uuid::Uuid,
    pub provider_key: String,
    pub display_name: String,
    pub authorization_url: String,
    pub token_url: String,
    pub userinfo_url: Option<String>,
    pub scopes: Vec<Option<String>>,
    pub oauth_client_id: Option<String>,
    pub oauth_client_secret: Option<String>,
    pub configured: bool,
    pub enabled: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// `"admin"` or `"env"` — see ADR-041. `"env"` rows are materialized and
    /// kept in sync by the startup env-var scan; only `enabled` is writable
    /// on them through the admin GraphQL mutation.
    pub config_source: String,
    /// The operator's base URL, for a provider whose endpoints are derived
    /// from one (`ProviderKind::required_issuer_field`). `None` on a
    /// fixed-endpoint provider, and on an issuer-derived one nobody has
    /// configured yet — which is the Keycloak row's state as seeded.
    pub issuer_url: Option<String>,
    /// A first sign-in through this provider admits a new account under
    /// `invite_only`, as a valid invitation would. Set by
    /// `OAUTH_<PROVIDER>_[<INSTANCE>_]ADMITS_NEW_USERS`; never under `closed`.
    pub admits_new_users: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSession {
    pub id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub expires_at: chrono::NaiveDateTime,
    pub revoked_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
    /// When this session was last used. Spec 036: an account may hold several
    /// at once, so "which of these is the one I am on?" needs an answer, and
    /// the concurrent bound needs something to evict by.
    pub last_seen_at: chrono::NaiveDateTime,
    /// Coarse origin — browser family and platform. Never an address.
    pub client_description: Option<String>,
    /// Which of the several ways a session can end applied to this one.
    pub ended_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewUserOAuthAccount {
    pub id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub provider_id: uuid::Uuid,
    pub provider_user_id: String,
    pub provider_email: Option<String>,
    pub access_token_encrypted: Option<String>,
    pub refresh_token_encrypted: Option<String>,
    pub token_expires_at: Option<chrono::NaiveDateTime>,
    pub linked_at: chrono::NaiveDateTime,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthAuthorizationSession {
    pub id: uuid::Uuid,
    pub provider_id: uuid::Uuid,
    pub oauth_provider_key: String,
    pub oauth_client_id: String,
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub return_to: Option<String>,
    /// Spec 035 (FR-016): an instance invitation carried across the provider
    /// redirect, when the visitor started from one.
    pub invitation_code: Option<String>,
    pub expires_at: chrono::NaiveDateTime,
    pub consumed_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewOAuthAuthorizationSession {
    pub id: uuid::Uuid,
    pub provider_id: uuid::Uuid,
    pub oauth_provider_key: String,
    pub oauth_client_id: String,
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub return_to: Option<String>,
    pub invitation_code: Option<String>,
    pub expires_at: chrono::NaiveDateTime,
    pub consumed_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthLinkChallenge {
    pub id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub provider_id: uuid::Uuid,
    pub provider_user_id: String,
    pub provider_email: Option<String>,
    pub challenge_code: String,
    pub expires_at: chrono::NaiveDateTime,
    pub consumed_at: Option<chrono::NaiveDateTime>,
    pub pending_access_token_encrypted: Option<String>,
    pub pending_refresh_token_encrypted: Option<String>,
    pub pending_token_expires_at: Option<chrono::NaiveDateTime>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct World {
    pub id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub game_system_id: Option<String>,
    pub interface_pack_id: Option<String>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    pub session_notes: Option<String>,
    /// Spec 017 (FR-007): GM-controlled, defaults to false. Gates whether
    /// the Actor Selection screen offers "create your own character".
    pub allow_player_created_actors: bool,
    /// Spec 020 (FR-003, research.md R1): GM-controlled, defaults to
    /// false. When true, Genie Session Resource holdings carry over into
    /// the next session instead of resetting to 0.
    pub genie_resource_carryover_enabled: bool,
    /// Spec 022 (FR-014/FR-015): GM-controlled default grid type
    /// ("square" | "hex" | "gridless") applied to a newly created scene
    /// when its own `gridType` isn't explicitly set. Never retroactively
    /// changes existing scenes.
    pub default_scene_grid_type: String,
    /// Spec 022 (FR-002a/FR-002b, ADR-046): the world's server-authoritative
    /// "currently launched" scene for Play. `None` = nothing launched yet
    /// (Play shows an empty/unloaded canvas). Set only via `launchScene`.
    pub active_scene_id: Option<uuid::Uuid>,
    /// Spec 046 FR-006, research R15: whether a hit on an NPC the Game Master
    /// runs is applied without an offer. Off by default; an encounter may
    /// override it (`world_combats.auto_apply`).
    pub auto_apply_npc_damage: bool,
    /// Spec 044 FR-030a: whether the player who holds a character may change
    /// its portrait and token. On by default; a Game Master turns it off.
    pub allow_player_actor_art: bool,
    /// Spec 088 (FR-040): when the GM last cleared the roll feed. A roll
    /// created at or before it is withheld from every path to a roll
    /// (`rolls::visibility::cleared`). `None` = never cleared.
    pub rolls_cleared_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Spec 105 (FR-018): what the Game Master writes for players about last
    /// time, apart from `session_notes`, which only they read.
    pub players_recap: Option<String>,
    pub players_recap_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Spec 105 (FR-035): a shared link to the world unfurls as its name,
    /// image and short description. Off by default.
    pub link_previews: bool,
}

// Policy struct disabled - table not implemented
// #[derive(Debug, Clone, Serialize, Deserialize)]
// pub struct Policy {
//     pub id: uuid::Uuid,
//     pub effect: PolicyEffectEnum,
//     pub resources: Vec<Option<String>>,
//     pub world_id: Option<uuid::Uuid>,
//     pub created_by: uuid::Uuid,
//     pub updated_by: uuid::Uuid,
//     pub created_at: chrono::NaiveDateTime,
//     pub updated_at: chrono::NaiveDateTime,
// }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldEvent {
    pub id: i64,
    pub world_id: uuid::Uuid,
    pub event_code: i32,
    pub token_event: Option<serde_json::Value>,
    pub created_at: chrono::NaiveDateTime,
    pub schema_version: i32,
    pub updated_at: chrono::NaiveDateTime,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
}

// ========== Scene Models (Phase 3.5) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub scene_id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub type_: String,
    pub grid_size: i32,
    pub grid_type: String,
    pub width: i32,
    pub height: i32,
    pub metadata: Option<serde_json::Value>,
    pub owner_id: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Relative path under `state.directories.asset_directory`, servable
    /// at `/assets/<path>` (native canvas authoring: map import sets
    /// this; `NULL` = no background art). Superseded by
    /// `background_asset_id` (spec 002, FR-018) — kept until every
    /// existing row is backfilled, see the 0006 migration's comment.
    pub background_image_path: Option<String>,
    /// Spec 002 (FR-018): the `canvas_image_assets` row (kind =
    /// `Background`) backing this scene's background image via RustFS,
    /// replacing `background_image_path`'s bare filesystem path.
    pub background_asset_id: Option<uuid::Uuid>,
    /// Spec 022: GM-authored Markdown source for the scene's player-facing
    /// summary (distinct from `description`, which predates this feature
    /// and is treated as plain text elsewhere).
    pub summary_markdown: Option<String>,
    /// Spec 022: sanitized HTML rendered from `summary_markdown` via the
    /// same Markdown pipeline lore entries use (`crate::markdown`), kept in
    /// sync on every write — never rendered client-side.
    pub summary_rendered_html: Option<String>,
    /// Spec 022: player-facing visibility. Defaults to `true` (hidden) at
    /// creation per spec.md's Clarifications — a GM explicitly un-hides a
    /// scene once it's ready to be seen.
    pub hidden: bool,
    /// Spec 022: the `scene_preview_images` row backing this scene's
    /// reduced-size preview/thumbnail image, distinct from the
    /// full-resolution background used in Play. `None` until a background
    /// image has been set and a preview successfully generated.
    pub preview_asset_id: Option<uuid::Uuid>,
    /// Playtest 2026-09-10 P9: the scene's baseline light — `bright`, `dim`
    /// or `dark` — which the engine's darkness layer draws from. Bright
    /// unless a Game Master or an imported map says otherwise.
    pub ambient_light: String,
    /// Spec 099 US5: the hour, 0 to 24, the scene's clock shows; `None`
    /// runs no clock, and the scene is lit by `ambient_light` alone.
    pub time_of_day: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub grid_size: Option<i32>,
    pub grid_type: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub metadata: Option<serde_json::Value>,
    /// Spec 022: `Some(_)` writes both `summary_markdown` and its rendered
    /// HTML together (set by the mutation impl, not passed through
    /// directly) — `None` leaves the summary untouched, matching this
    /// struct's existing "`None` = don't touch column" convention.
    pub summary_markdown: Option<String>,
    pub summary_rendered_html: Option<String>,
    /// Spec 022: set only by `updateSceneHidden`'s impl, not by the
    /// general `updateScene` mutation.
    pub hidden: Option<bool>,
    /// Spec 022: set only by preview-generation code after a background
    /// image is (re)set, not exposed through any GraphQL input.
    pub preview_asset_id: Option<uuid::Uuid>,
}

// ========== Canvas Image Asset Models (Spec 002) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanvasImageAsset {
    pub asset_id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub scene_id: Option<uuid::Uuid>,
    pub owner_user_id: uuid::Uuid,
    pub storage_path: String,
    pub original_format: String,
    pub width_px: i32,
    pub height_px: i32,
    pub byte_size: i64,
    pub kind: crate::db_types::CanvasImageAssetKindEnum,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Lowercase hex SHA-256 of the STORED WebP bytes (spec 028 FR-005).
    ///
    /// `None` on rows written before the fingerprint backfill reached them.
    /// Callers must read that as "the client must fetch this", never as
    /// "unchanged" — see `thunderforge_cache_core::delta::compute_plan`.
    pub content_hash: Option<String>,
    /// Spec 088 (FR-029): the base map this background was made from, by its
    /// `maps.json` id. `None` for every other image.
    pub base_map_id: Option<String>,
}

// ========== Wall Models (Phase 6) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Wall {
    pub wall_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub blocks_vision: bool,
    pub blocks_movement: bool,
    pub door_state: String,
    pub metadata: Option<serde_json::Value>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Who may change the door's state, not the state itself. See the
    /// migration and `thunderforge_canvas_core::wall::Wall::locked`.
    pub locked: bool,
    /// Not drawn for players until revealed. Presentation only.
    pub secret: bool,
    /// The level of the scene this stands on. Never null: see the
    /// `scene_levels` migration.
    pub level_id: uuid::Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallUpdate {
    pub x1: Option<f64>,
    pub y1: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
    pub blocks_vision: Option<bool>,
    pub blocks_movement: Option<bool>,
    pub door_state: Option<String>,
    pub metadata: Option<serde_json::Value>,
    pub updated_by: uuid::Uuid,
    pub locked: Option<bool>,
    pub secret: Option<bool>,
}

// ========== Interactive Models (spec 030: interactive elements) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Interactive {
    pub interactive_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub subject_kind: String,
    pub subject_ref: Option<uuid::Uuid>,
    pub geometry: Option<serde_json::Value>,
    pub effect_id: Option<String>,
    pub effect_config: Option<serde_json::Value>,
    pub trigger: String,
    pub activation: String,
    pub fire_mode: String,
    pub fired_at: Option<chrono::NaiveDateTime>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// The level of the scene this stands on. Never null: see the
    /// `scene_levels` migration.
    pub level_id: uuid::Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractionRequest {
    pub request_id: uuid::Uuid,
    pub interactive_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub requested_by: uuid::Uuid,
    pub state: String,
    pub decided_by: Option<uuid::Uuid>,
    pub decided_at: Option<chrono::NaiveDateTime>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// The token the request is about, when it is about one (travel).
    pub token_id: Option<uuid::Uuid>,
}

// ========== Scene levels ==========

/// One level of a scene: a board of its own, in a stack the scene orders.
///
/// The entry level's board columns are kept equal to its scene's by a
/// database trigger, so the scene's own columns still answer every reader
/// that predates levels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneLevel {
    pub level_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub name: String,
    pub sort_order: i32,
    pub is_entry: bool,
    pub hidden: bool,
    pub background_image_path: Option<String>,
    pub background_asset_id: Option<uuid::Uuid>,
    pub width: i32,
    pub height: i32,
    pub ambient_light: String,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

// ========== LightSource Models (native canvas authoring) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LightSource {
    pub light_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub intensity: f64,
    pub color: Option<String>,
    pub attached_token_id: Option<uuid::Uuid>,
    pub casts_shadows: bool,
    pub metadata: Option<serde_json::Value>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// How far the light is bright (spec 045 FR-061). `radius` is how far it
    /// reaches at all: its dim reach. Never beyond it.
    pub bright_radius: f64,
    /// The level of the scene this stands on. Never null: see the
    /// `scene_levels` migration.
    pub level_id: uuid::Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LightSourceUpdate {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub radius: Option<f64>,
    pub intensity: Option<f64>,
    pub color: Option<String>,
    pub attached_token_id: Option<uuid::Uuid>,
    pub casts_shadows: Option<bool>,
    pub metadata: Option<serde_json::Value>,
    pub updated_by: uuid::Uuid,
    pub bright_radius: Option<f64>,
}

// ========== Shape Models (native canvas authoring) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shape {
    pub shape_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub kind: String,
    pub geometry: serde_json::Value,
    pub text: Option<String>,
    pub style: Option<serde_json::Value>,
    pub visible_to_players: bool,
    pub metadata: Option<serde_json::Value>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// The level of the scene this stands on. Never null: see the
    /// `scene_levels` migration.
    pub level_id: uuid::Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapeUpdate {
    pub geometry: Option<serde_json::Value>,
    pub text: Option<String>,
    pub style: Option<serde_json::Value>,
    pub visible_to_players: Option<bool>,
    pub metadata: Option<serde_json::Value>,
    pub updated_by: uuid::Uuid,
}

// ========== Token Models (Phase 3.5) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub token_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub actor_id: Option<uuid::Uuid>,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale: f64,
    pub metadata: Option<serde_json::Value>,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    pub owner_user_id: Option<uuid::Uuid>,
    pub is_primary: bool,
    pub photo_url: Option<String>,
    /// What this token represents: `character`, `npc`, `vehicle`, `object`.
    ///
    /// Parsed through `thunderforge_canvas_core::TokenKind`, which is also
    /// where its appearance is decided — a kind and how it reads on the board
    /// are one decision, not two.
    pub token_type: String,
    /// Playtest 2026-09-10 P7: whether players may read this token's name.
    /// A Game Master always can; `graphql::token_art` withholds it from
    /// everyone else.
    pub name_visible_to_players: bool,
    /// Spec 046 (ADR-102): whether this token *is* its actor. A linked token
    /// has no hit points of its own and reads and writes its actor's system
    /// data; an unlinked copy holds `system_data`.
    pub linked: bool,
    /// An unlinked copy's own `resource_data`-shaped record, seeded from its
    /// actor when placed. Always `None` on a linked token (a CHECK says so).
    pub system_data: Option<serde_json::Value>,
    /// The level of the scene this stands on. Never null: see the
    /// `scene_levels` migration.
    pub level_id: uuid::Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUpdate {
    pub actor_id: Option<uuid::Uuid>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub rotation: Option<f64>,
    pub scale: Option<f64>,
    pub metadata: Option<serde_json::Value>,
    pub owner_user_id: Option<uuid::Uuid>,
    pub is_primary: Option<bool>,
    /// Doubly-optional so art can be *removed*, not only replaced.
    ///
    /// A plain `Option<T>` here means "leave this column alone when
    /// `None`", which is what makes every other field a partial update —
    /// and which leaves no way to express "set this column to NULL". The
    /// nested form reads: outer `None` leaves the column, `Some(None)`
    /// writes NULL, `Some(Some(v))` writes `v`.
    pub photo_url: Option<Option<String>>,
    /// `None` leaves the kind alone; `Some` reclassifies the token.
    pub token_type: Option<String>,
}

// ========== Fog Mask Models (Phase 3.5) ==========

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FogMask {
    pub fog_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    #[serde(skip)]
    pub bitmap_data: Vec<u8>,
    pub version: i32,
    pub width: i32,
    pub height: i32,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// The level of the scene this stands on. Never null: see the
    /// `scene_levels` migration.
    pub level_id: uuid::Uuid,
}

impl FogMask {
    /// Get bitmap data as base64 for transmission
    pub fn bitmap_data_base64(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(&self.bitmap_data)
    }
}

// ============================================================================
// Phase 4.8.1: System-Agnostic Actor Data Architecture
// ============================================================================

/// Universal actor registry - stores actor identity, ownership, location, type
/// Same schema for D&D 5e characters, Pathfinder NPCs, hazards, props, light sources
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldActor {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub scene_id: uuid::Uuid,
    pub actor_type: String, // 'character', 'npc', 'hazard', 'prop', 'light_source', 'vehicle'
    pub game_system_id: Option<String>, // NULL for non-game objects, 'dnd5e'/'pathfinder2e' for game systems
    pub label: String,
    pub created_by: uuid::Uuid,
    pub owned_by: uuid::Uuid,
    pub is_public: bool,
    pub is_npc: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    pub description: Option<String>,
    /// Spec 017: GM-set flag offering this (PC-only) actor to a joining
    /// player on the Actor Selection screen. Independent of claim state —
    /// see `world_actor_claims` for who currently has it claimed.
    pub available_for_claim: bool,
    /// Spec 046 FR-016: a named individual ("Boblin the goblin"). Its tokens
    /// are placed linked; any other NPC's are placed as copies.
    pub is_unique: bool,
    /// Owner decision 2026-09-15: whether players may see this NPC. Hidden
    /// by default. Read only through `auth::npc_visibility`; a player
    /// character ignores it.
    pub visible_to_players: bool,
    /// Spec 044 FR-030b: the Game Master has locked this character's look, so
    /// its holder's grant (`auth::actor_imagery`) does not apply to it.
    pub art_locked: bool,
    /// Spec 048 FR-033a: where this came from. Stated by every writer;
    /// the database has no default.
    pub origin: crate::compendium::origin::ContentOrigin,
}

/// Spec 010: an actor's "ownership block" entry — one explicit
/// (actor, world member, permission level) grant. Absence of a row means
/// default Viewer access (see `auth::actor_permissions::require_actor_permission`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorPermission {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub level: String,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 063 FR-007: a claim created this row, rather than a Game Master
    /// granting it by hand. Releasing the claim deletes the row only while
    /// this is set, and a hand edit clears it (FR-008).
    pub granted_by_claim: bool,
}

/// Spec 010: a revocable, uncapped shareable link for one actor
/// (`createActorShareLink`/`revokeActorShareLink`/`sharedActor`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorShare {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub share_code: String,
    pub created_by: uuid::Uuid,
    pub revoked: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 017: a claimed (PC-only) actor — one active claim per actor and
/// per world member, both enforced by `UNIQUE` constraints on this table
/// (see specs/017-invite-actor-selection/data-model.md, research.md §4).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorClaim {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub world_member_id: uuid::Uuid,
    pub claimed_at: chrono::DateTime<chrono::Utc>,
}

/// System-specific actor data - five semantic JSONB columns
/// Same column names for all systems, different JSON structure per system
/// Example: D&D 5e ability_data = { "strength": 10, "dexterity": 12, ... }
/// Example: Pathfinder ability_data = { "strength_mod": 0, "reflex_mod": 2, ... }
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorSystemData {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub game_system_id: String, // 'dnd5e', 'pathfinder2e', 'coc7e', etc.
    pub ability_data: Option<serde_json::Value>, // Base ability scores/modifiers
    pub resource_data: Option<serde_json::Value>, // HP, mana, sanity, focus, etc.
    pub proficiency_data: Option<serde_json::Value>, // Skills, weapon/armor proficiencies
    pub trait_data: Option<serde_json::Value>, // Class, subclass, feats, backgrounds
    pub spell_data: Option<serde_json::Value>, // Spellbook, slots, prepared spells
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

// ========== Membership Models (Phase 4.10) ==========

// NOTE: WorldInvite models - table created via migration 2026-05-06-120000-0007

/// World invite code record from database
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldInvite {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub invite_code: String,
    /// Spec 088 (FR-012): `None` is no limit.
    pub max_uses: Option<i32>,
    pub used_count: i32,
    pub expires_at: Option<chrono::NaiveDateTime>,
    pub created_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 027 (FR-002): explicit retirement. Distinct from expiry and from
    /// exhaustion — a GM sets this to kill a leaked link outright.
    pub revoked: bool,
    /// Spec 027 (FR-003): the link this one replaced, when it was created by
    /// rotation. `None` on an original.
    pub rotated_from: Option<uuid::Uuid>,
}

/// New world invite for insertion
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewWorldInvite {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub invite_code: String,
    /// Spec 088 (FR-012): `None` is no limit.
    pub max_uses: Option<i32>,
    pub used_count: i32,
    pub expires_at: Option<chrono::NaiveDateTime>,
    pub created_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 027: a freshly issued link is never born revoked. Present on the
    /// insert struct so a rotation cannot accidentally rely on the column
    /// default while setting `rotated_from` beside it.
    pub revoked: bool,
    /// Spec 027 (FR-003): set to the retired link's id when this row is a
    /// rotation replacement; `None` for a link created from scratch.
    pub rotated_from: Option<uuid::Uuid>,
}

// NOTE: WorldMember models - table created via migration 2026-05-06-120100-0008

/// World membership record from database
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldMember {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub role: String,
    pub joined_at: chrono::NaiveDateTime,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// New world member for insertion
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewWorldMember {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub role: String,
    pub joined_at: chrono::NaiveDateTime,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

// ============================================================================
// Spec 012: World Lore Wiki
// ============================================================================

/// A world-scoped wiki page. `content`/`current_revision_id` are
/// denormalized copies of the latest `world_lore_revisions` row, kept in
/// sync on every save (data-model.md).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreEntry {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub title: String,
    pub slug: String,
    pub content: String,
    pub current_revision_id: Option<uuid::Uuid>,
    pub created_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 031 (FR-038): the entry this one sits under, or `None` for a
    /// root. Nullable because a root's absent parent is a fact about the
    /// tree, not a value nobody got around to filling in.
    pub parent_id: Option<uuid::Uuid>,
    /// Spec 105 (R4): a draft or a secret. Seen by whoever runs the world,
    /// and by a player only once it is shown to them or the party, or when
    /// they hold an explicit grant on it.
    pub hidden: bool,
    /// Spec 108 (US1): the cover, one of the entry's own lore images, and
    /// the point of it every crop keeps in frame (0 to 1 across and down).
    pub cover_asset_id: Option<uuid::Uuid>,
    pub cover_focal_x: f32,
    pub cover_focal_y: f32,
    /// Spec 108 (US1): the image beside the opening paragraph, and its
    /// caption.
    pub lead_asset_id: Option<uuid::Uuid>,
    pub lead_caption: Option<String>,
    /// Spec 108 (US1): the opening paragraph's first letter set large.
    pub drop_cap: bool,
    /// Spec 108 (US3): a built-in kind's key or a custom kind's id.
    pub kind: Option<String>,
    /// Spec 108 (US3): `{field key: text}`; kept when a field goes.
    pub field_values: serde_json::Value,
    /// Spec 108 (US5): a date or range on the world's calendar.
    pub date_start_year: Option<i32>,
    pub date_start_month: Option<i32>,
    pub date_start_day: Option<i32>,
    pub date_end_year: Option<i32>,
    pub date_end_month: Option<i32>,
    pub date_end_day: Option<i32>,
}

/// An immutable snapshot of a lore entry's Markdown content at one point
/// in save time (FR-016). Never updated or deleted after insert.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreRevision {
    pub id: uuid::Uuid,
    pub lore_entry_id: uuid::Uuid,
    pub content_markdown: String,
    pub author_id: uuid::Uuid,
    pub restored_from_revision_id: Option<uuid::Uuid>,
    pub created_at: chrono::NaiveDateTime,
}

/// New lore revision for insertion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewLoreRevision {
    pub id: uuid::Uuid,
    pub lore_entry_id: uuid::Uuid,
    pub content_markdown: String,
    pub author_id: uuid::Uuid,
    pub restored_from_revision_id: Option<uuid::Uuid>,
    pub created_at: chrono::NaiveDateTime,
}

/// A lore entry's "ownership block" entry — one explicit (lore entry,
/// world member, permission level) grant. Absence of a row means default
/// Viewer access. Direct structural mirror of `ActorPermission` (spec
/// 010), generalized to lore entries (data-model.md).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LorePermission {
    pub id: uuid::Uuid,
    pub lore_entry_id: uuid::Uuid,
    pub world_member_user_id: uuid::Uuid,
    pub level: String,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// An uploaded/pasted image attached to a lore entry (FR-008/009),
/// stored under a UUID-based RustFS object key (never the filename).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreImageAsset {
    pub id: uuid::Uuid,
    pub lore_entry_id: uuid::Uuid,
    pub uploaded_by: uuid::Uuid,
    pub original_filename: Option<String>,
    pub content_type: String,
    pub byte_size: i64,
    pub created_at: chrono::NaiveDateTime,
}

/// Spec 105 (FR-030): one of a world's four images, one per role.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldImage {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub role: String,
    pub uploaded_by: uuid::Uuid,
    pub content_type: String,
    pub byte_size: i64,
    pub width: i32,
    pub height: i32,
    pub created_at: chrono::NaiveDateTime,
}

/// New lore image asset for insertion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewLoreImageAsset {
    pub id: uuid::Uuid,
    pub lore_entry_id: uuid::Uuid,
    pub uploaded_by: uuid::Uuid,
    pub original_filename: Option<String>,
    pub content_type: String,
    pub byte_size: i64,
    pub created_at: chrono::NaiveDateTime,
}

// ============================================================================
// Spec 013: Items & Inventory
// ============================================================================

/// Spec 013: a world-scoped Item — mirrors `WorldActor`'s shape. Name is
/// deliberately NOT unique per world (FR-019); a `suggestItemName` query
/// nudges the DM with "did you mean?" instead of enforcing uniqueness.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldItem {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub icon_asset_id: Option<uuid::Uuid>,
    pub created_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 046 research R2: what this is as an attack. Melee reach, in the
    /// system's units; `None` when it declares none.
    pub reach: Option<f64>,
    /// Ranged distances, in the system's units.
    pub range_normal: Option<f64>,
    pub range_long: Option<f64>,
    /// Decision 3: whether it needs to see its target. Defaults to true.
    pub needs_line_of_sight: bool,
    /// `action`, `bonus_action`, `reaction`, `legendary` or `free`.
    pub action_cost: String,
    /// How many legendary actions a use spends.
    pub legendary_cost: i32,
    /// Abilities one use makes, in order (FR-044). Empty for a single attack.
    pub multiattack: Vec<Option<uuid::Uuid>>,
    /// Spec 084: the item properties the system declares (`two_handed`).
    pub properties: Vec<Option<String>>,
    /// Spec 048 FR-033a: where this came from. Stated by every writer;
    /// the database has no default.
    pub origin: crate::compendium::origin::ContentOrigin,
    /// Spec 048: pounds, as a sheet lists it.
    pub weight: Option<f64>,
}

/// Spec 013: an item's ownership-block entry — direct structural mirror of
/// `ActorPermission` (spec 010), generalized to items.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPermission {
    pub id: uuid::Uuid,
    pub item_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub level: String,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 013: a structured, system-agnostic effect attached to an Item
/// (heal/damage/modifier/attack_roll). `trigger_kind` is scaffolded per
/// FR-004a but not evaluated by any code path in this pass.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemEffect {
    pub id: uuid::Uuid,
    pub item_id: uuid::Uuid,
    pub effect_type: String,
    pub formula: String,
    pub target: String,
    pub trigger_kind: Option<String>,
    pub sort_order: i32,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 013: a revocable, uncapped shareable link for one Item — direct
/// structural mirror of `ActorShare` (spec 010).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemShare {
    pub id: uuid::Uuid,
    pub item_id: uuid::Uuid,
    pub share_code: String,
    pub created_by: uuid::Uuid,
    pub revoked: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 013: one (Actor, Item, quantity) inventory row. `item_id` is
/// nullable — nulled via `ON DELETE SET NULL` when the referenced Item is
/// deleted (FR-017), with `item_name_snapshot` retained so the row can
/// still render "X (deleted item)" afterward.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorInventoryEntry {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub item_id: Option<uuid::Uuid>,
    pub item_name_snapshot: String,
    pub quantity: i32,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Provenance, retrofitted onto a table that predates it. Nullable
    /// because rows written before the retrofit have no recorded author and
    /// inventing one would be a lie; every write site sets both.
    pub created_by: Option<uuid::Uuid>,
    pub updated_by: Option<uuid::Uuid>,
    /// Spec 048: a link to a staged piece the GM has not adopted yet. Never
    /// set together with `item_id`.
    pub staged_id: Option<uuid::Uuid>,
    pub equipped: bool,
    pub attuned: bool,
}

// ============================================================================
// Spec 015: DMCA Notice-and-Takedown (content moderation)
// ============================================================================

/// Spec 015: one append-only event in a takedown case's lifecycle
/// (notice received, disabled, counter-notice forwarded, restored, etc.).
/// Deliberately has NO foreign keys to worlds/users/content tables —
/// FR-013 requires this history to survive deletion of any of them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentModerationAction {
    pub id: uuid::Uuid,
    pub case_id: uuid::Uuid,
    pub action_type: String,
    pub entity_type: String,
    pub entity_id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub account_id: Option<uuid::Uuid>,
    pub claimant_name: String,
    pub claimant_contact: String,
    pub copyrighted_work_description: String,
    pub infringing_material_location: String,
    pub good_faith_statement: bool,
    pub accuracy_statement: bool,
    pub signature: String,
    pub validity_result: Option<String>,
    pub missing_elements: Option<Vec<Option<String>>>,
    pub counter_notice_id: Option<uuid::Uuid>,
    pub restoration_due_at: Option<chrono::DateTime<chrono::Utc>>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: Option<uuid::Uuid>,
}

/// New moderation event for insertion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewContentModerationAction {
    pub case_id: uuid::Uuid,
    pub action_type: String,
    pub entity_type: String,
    pub entity_id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub account_id: Option<uuid::Uuid>,
    pub claimant_name: String,
    pub claimant_contact: String,
    pub copyrighted_work_description: String,
    pub infringing_material_location: String,
    pub good_faith_statement: bool,
    pub accuracy_statement: bool,
    pub signature: String,
    pub validity_result: Option<String>,
    pub missing_elements: Option<Vec<String>>,
    pub counter_notice_id: Option<uuid::Uuid>,
    pub restoration_due_at: Option<chrono::DateTime<chrono::Utc>>,
    pub created_by: Option<uuid::Uuid>,
}

// ============================================================================
// Spec 014: Dice Rolling Engine (world_roll_records)
// ============================================================================

/// Spec 014 (FR-014): one immutable, durable record of a resolved dice
/// roll. `detail` stores the full `thunderforge_dice::RollResolution`
/// (every `DieOutcome`) as JSON; `result_kind`/`result_value` are
/// denormalized out of it for cheap sorting/display in a history list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollRecord {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub triggered_by: uuid::Uuid,
    pub formula: String,
    pub bindings: Option<serde_json::Value>,
    pub detail: serde_json::Value,
    pub result_kind: String,
    pub result_value: f64,
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// How the system's adjudicator judged it; `None` when nothing did.
    pub outcome: Option<serde_json::Value>,
    /// Spec 081: `everyone`, `gm_eyes` or `gm_only` (`rolls::visibility`).
    pub visibility: String,
    /// Spec 081: what the roll was for ("Stealth", "Longsword").
    pub label: Option<String>,
    /// Spec 081: when the GM showed a hidden roll to the table.
    pub revealed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub revealed_by: Option<uuid::Uuid>,
    /// Spec 084: the sheet the roll was made from, where there was one.
    pub actor_id: Option<uuid::Uuid>,
    /// Spec 084: `check`, `attack` or `damage`; `None` for a typed formula.
    pub roll_kind: Option<String>,
    pub check_id: Option<String>,
    /// Spec 084: the facet ids that shaped this roll.
    pub facets: Vec<Option<String>>,
    /// Spec 084: the roll this one rerolled, and what the reroll spent.
    pub reroll_of: Option<uuid::Uuid>,
    pub reroll_spent: Option<String>,
    /// Spec 103: the token the roll was said as, and its name then.
    pub speaker_token_id: Option<uuid::Uuid>,
    pub speaker_label: Option<String>,
}

impl RollRecord {
    /// The facet ids, without the nulls Postgres arrays allow.
    pub fn facet_ids(&self) -> Vec<String> {
        self.facets.iter().flatten().cloned().collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewRollRecord {
    pub world_id: uuid::Uuid,
    pub triggered_by: uuid::Uuid,
    pub formula: String,
    pub bindings: Option<serde_json::Value>,
    pub detail: serde_json::Value,
    pub result_kind: String,
    pub result_value: f64,
    pub outcome: Option<serde_json::Value>,
    pub visibility: String,
    pub label: Option<String>,
    pub actor_id: Option<uuid::Uuid>,
    pub roll_kind: Option<String>,
    pub check_id: Option<String>,
    pub facets: Vec<Option<String>>,
    pub reroll_of: Option<uuid::Uuid>,
    pub reroll_spent: Option<String>,
    pub speaker_token_id: Option<uuid::Uuid>,
    pub speaker_label: Option<String>,
    /// Spec 123: `app`, `assistant` or `discord`.
    pub source: String,
}

impl NewRollRecord {
    /// A roll seen by everyone, with no label, sheet, facets or reroll link.
    pub fn plain(
        world_id: uuid::Uuid,
        triggered_by: uuid::Uuid,
        formula: String,
        detail: serde_json::Value,
        result_kind: &str,
        result_value: f64,
    ) -> Self {
        Self {
            world_id,
            triggered_by,
            formula,
            bindings: None,
            detail,
            result_kind: result_kind.to_string(),
            result_value,
            outcome: None,
            visibility: "everyone".to_string(),
            label: None,
            actor_id: None,
            roll_kind: None,
            check_id: None,
            facets: Vec::new(),
            reroll_of: None,
            reroll_spent: None,
            speaker_token_id: None,
            speaker_label: None,
            source: "app".to_string(),
        }
    }
}

// ============================================================================
// Spec 018 (User Story 7): Genie Session Loop — Session Wish Pool, Doom
// Clock, Puzzle Clocks, Session Resource holdings, and trade proposals.
// data-model.md "Session Wish Pool + Doom Clock", "world_genie_puzzle_clocks",
// "world_genie_resource_holdings".
// ============================================================================

// ============================================================================
// Play-view Chat + Combat (world_chat_messages, world_combats,
// world_combatants). Both ride the existing `world_events` bus rather than
// introducing a transport of their own — see `world_events.rs`'s
// EVENT_CODE_CHAT_MESSAGE / EVENT_CODE_COMBAT_CHANGED.
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub scene_id: Option<uuid::Uuid>,
    pub author_user_id: uuid::Uuid,
    pub author_label: String,
    pub body: String,
    pub gm_only: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 103: the token the line was said as, and its name then.
    pub speaker_token_id: Option<uuid::Uuid>,
    pub speaker_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewChatMessage {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub scene_id: Option<uuid::Uuid>,
    pub author_user_id: uuid::Uuid,
    pub author_label: String,
    pub body: String,
    pub gm_only: bool,
    pub speaker_token_id: Option<uuid::Uuid>,
    pub speaker_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Combat {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub scene_id: Option<uuid::Uuid>,
    pub round: i32,
    pub active_combatant_id: Option<uuid::Uuid>,
    pub ended_at: Option<chrono::NaiveDateTime>,
    pub created_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 046 FR-006: this encounter's auto-apply override. `None` uses the
    /// world's `auto_apply_npc_damage`.
    pub auto_apply: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Combatant {
    pub id: uuid::Uuid,
    pub combat_id: uuid::Uuid,
    pub actor_id: Option<uuid::Uuid>,
    pub token_id: Option<uuid::Uuid>,
    pub label: String,
    pub initiative: i32,
    pub tiebreak: i32,
    pub is_npc: bool,
    pub active: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 046: `hit_points` or `game_master` while out of the fight.
    pub downed_by: Option<String>,
    /// Spec 046 US6: `creature`, or `lair` — no token, no actor, initiative
    /// count 20, losing ties.
    pub kind: String,
}

// Genie's session rows — eleven structs for its Wish Pool, Doom Clock,
// Puzzle Clocks, holdings, trades and shop listings — stood here. They are
// `packs/systems/genie/server/src/session/models.rs` now: the server has no
// reason to hold a struct for a Doom Clock, and holding one is what made
// this file a place every ruleset eventually adds to (spec 032, ADR-063).

// ============================================================================
// Spec 025: World Abilities Compendium
// ============================================================================

/// Spec 025: a world-scoped Ability (spell / feat / power / talent). Mirrors
/// `WorldItem`'s shape with two deliberate differences:
///
/// * `updated_by` is present — `WorldItem` carries only `created_by`, but
///   spec 025 FR-027 requires both per Constitution Principle III.
/// * `gm_only` is the visibility control (FR-024a). It is deliberately NOT a
///   level in the ownership block: `ActorPermissionLevel`'s lowest value
///   (`Viewer`) is also its default for a member with no row, so the permission
///   model structurally cannot express "hidden". Mirrors `scenes.hidden`.
///
/// Name is NOT unique per world (FR-006); `suggest_ability_name` nudges with
/// "did you mean?" rather than enforcing uniqueness.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldAbility {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub classification: String,
    /// The value on this type's declared grade, where it declares one.
    ///
    /// `None` for an ungraded type, which is most of them. Unconstrained in
    /// the database on purpose: a system narrowing its range later must not
    /// silently edit content authored under the old one (FR-023).
    pub grade: Option<i32>,
    pub gm_only: bool,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 046 research R2: what this is as an attack. Melee reach, in the
    /// system's units; `None` when it declares none.
    pub reach: Option<f64>,
    /// Ranged distances, in the system's units.
    pub range_normal: Option<f64>,
    pub range_long: Option<f64>,
    /// Decision 3: whether it needs to see its target. Defaults to true.
    pub needs_line_of_sight: bool,
    /// `action`, `bonus_action`, `reaction`, `legendary` or `free`.
    pub action_cost: String,
    /// How many legendary actions a use spends.
    pub legendary_cost: i32,
    /// Abilities one use makes, in order (FR-044). Empty for a single attack.
    pub multiattack: Vec<Option<uuid::Uuid>>,
    /// Spec 048 FR-033a: where this came from. Stated by every writer;
    /// the database has no default.
    pub origin: crate::compendium::origin::ContentOrigin,
}

/// Spec 025: an ability's ownership-block entry — structural mirror of
/// `ItemPermission` (spec 013). Governs EDIT RIGHTS ONLY; absence of a row
/// means Viewer (read-only), never hidden — see `WorldAbility::gm_only`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbilityPermission {
    pub id: uuid::Uuid,
    pub ability_id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub level: String,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 025 (FR-015): one authored effect on an ability. Structurally
/// identical to `ItemEffect` so a future resolution engine can consume both
/// through one path. Inert data — FR-019 forbids this spec from resolving,
/// rolling, or applying it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbilityEffect {
    pub id: uuid::Uuid,
    pub ability_id: uuid::Uuid,
    pub effect_type: String,
    pub formula: String,
    pub target: String,
    /// Scaffolded per FR-020; evaluated by nothing in this pass.
    pub trigger_kind: Option<String>,
    pub sort_order: i32,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 025 (FR-021): one ability an actor knows.
///
/// `ability_id` is nullable and `ON DELETE SET NULL` — deleting an ability
/// never blocks on actors knowing it (FR-023). `ability_name_snapshot` keeps a
/// tombstoned row identifiable. No quantity: an actor either knows an ability
/// or does not.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorAbilityEntry {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub ability_id: Option<uuid::Uuid>,
    pub ability_name_snapshot: String,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 048: a link to a staged piece the GM has not adopted yet. Never
    /// set together with `ability_id`.
    pub staged_id: Option<uuid::Uuid>,
    /// Spec 048: how the actor has this ability, as a sheet records it.
    pub prepared: Option<bool>,
    pub granted_by: Option<String>,
    pub uses_max: Option<i16>,
    pub uses_used: Option<i16>,
    /// `short_rest`, `long_rest`, `dawn` or `none`.
    pub recharge: Option<String>,
    /// Spec 119: what the character chose for the feature ("Protector").
    pub choice: Option<String>,
    /// Spec 122: the feature as this character's sheet prints it, where
    /// that is the character's own (its choices' text, computed numbers).
    pub details: Option<String>,
    /// Spec 122: the character's own attack with it, from its sheet; its
    /// `effects` replace the ability's to-hit and damage for this actor.
    pub attack: Option<serde_json::Value>,
}

/// Spec 025 (FR-032): a share link for one ability. `revoked` is a soft flag,
/// never a row delete — FR-036 needs a revoked link to render a distinct "no
/// longer available" state, which a deleted row could not distinguish from a
/// code that never existed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbilityShare {
    pub id: uuid::Uuid,
    pub ability_id: uuid::Uuid,
    pub share_code: String,
    pub created_by: uuid::Uuid,
    pub revoked: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

// ============================================================================
// Spec 031 (US8): actor imagery and the Game Master's item price note
// ============================================================================

/// Spec 031 (FR-036): one image an actor has, named by what it is *for*.
///
/// Rows keyed by role rather than `portrait_asset_id`/`token_asset_id`
/// columns on `world_actors` — ADR-057 argues the case, and the deferred
/// talking/not-talking/background set is what settles it: three more roles,
/// not three more columns and a second mechanism to read them through.
///
/// `role` is open text. `mutations_actor_images.rs` names the two this
/// feature uses; a role no code recognises is ignored rather than rendered.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldActorImage {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub role: String,
    pub asset_id: uuid::Uuid,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// Spec 044 FR-035: the hero spec that drew this image, or `None` when it
    /// was uploaded as a file. Checked by `heroes::spec_schema` before it is
    /// written; untrusted input stored beside the image, never read as a
    /// command.
    pub hero_spec: Option<serde_json::Value>,
}

/// Spec 031 (FR-037): what a Game Master says an item costs.
///
/// Presentational only (ADR-058). Nothing spends, deducts or settles with
/// this value; a game system with its own economy — `world_genie_shop_listings`
/// prices per *vendor* — continues to own trade and may display, ignore or
/// override this. `currency_label` is free text because this layer names no
/// currency system, and `is_suggested` carries intent, not behaviour.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldItemPrice {
    pub id: uuid::Uuid,
    pub item_id: uuid::Uuid,
    pub amount: i32,
    pub currency_label: Option<String>,
    pub is_suggested: bool,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

// ============================================================================
// Spec 034: Optional lore synchronisation to an external repository
// ============================================================================

/// A world's link to one external repository.
///
/// **There is no credential column, deliberately.** The installation reference
/// is not a secret, and the token derived from it is short-lived and never
/// persisted (FR-036d). That is what keeps FR-035's "never appears in logs"
/// achievable rather than aspirational: this row can be read in full while
/// diagnosing a connection without anything sensitive coming with it.
///
/// `host_kind` and `installation_ref` are read at the grant boundary and
/// nowhere else (FR-004c). No component past the grant may branch on either,
/// and neither is exposed through the GraphQL surface at any depth.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreRepositoryConnection {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub host_kind: String,
    pub installation_ref: String,
    pub repository_ref: String,
    pub branch: String,
    pub directory: String,
    pub incoming_enabled: bool,
    /// FR-038: synchronisation does not begin until this is set. A `None` row
    /// is never picked up by the background task.
    pub notice_acknowledged_at: Option<chrono::NaiveDateTime>,
    pub state: String,
    pub state_reason: Option<String>,
    /// FR-040a. What was **observed** at the last run, not a guarantee —
    /// visibility changes at the host without telling us, so anywhere this is
    /// shown must say when it was last seen.
    pub repository_is_public: Option<bool>,
    pub visibility_checked_at: Option<chrono::NaiveDateTime>,
    pub deactivated_at: Option<chrono::NaiveDateTime>,
    pub deactivated_reason: Option<String>,
    pub last_synced_at: Option<chrono::NaiveDateTime>,
    pub last_written_commit: Option<String>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// One attempt to bring a repository into agreement with a world.
///
/// Retained rather than overwritten: FR-030's backoff and FR-029's "notify
/// once rather than repeatedly" are both statements about a *history* of
/// attempts, and a single mutable status column expresses neither.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreSyncRun {
    pub id: uuid::Uuid,
    pub connection_id: uuid::Uuid,
    pub started_at: chrono::NaiveDateTime,
    pub finished_at: Option<chrono::NaiveDateTime>,
    pub outcome: Option<String>,
    pub from_commit: Option<String>,
    pub to_commit: Option<String>,
    pub entries_written: i32,
    pub failure_reason: Option<String>,
    pub attempt: i32,
}

/// A change observed in the repository that the world does not have, waiting
/// for a person to decide about it (spec 034 Key Entities, User Story 3).
///
/// Every field here exists to keep one rule, and the rules are the point of
/// the row rather than a property of the code that happens to read it:
///
/// * `lore_entry_id` is `None` for a file carrying no identifier we recognise
///   — FR-027's proposed new entry. There is no column holding a guess at
///   which entry such a file "probably" is, because a guess by path or title
///   is exactly what FR-027 forbids.
/// * `also_changed_in_app`, with `base_revision_id` and `app_revision_id`, is
///   FR-024's evidence: what to present, and that there are two of them. There
///   is no merged text anywhere in this struct and there must never be.
/// * `status` is FR-023 and FR-026: the row is inert until a named user moves
///   it off `pending`, and a deletion is a proposal like any other.
/// * `applied_revision_id` is FR-025's mark of origin — an accepted change
///   becomes an ordinary `world_lore_revisions` row, and a revision is
///   repository-originated exactly when one of these points at it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LorePendingIncomingChange {
    pub id: uuid::Uuid,
    pub connection_id: uuid::Uuid,
    /// `None` means "this proposes a new entry" (FR-027), never "we could not
    /// work out which entry it was".
    pub lore_entry_id: Option<uuid::Uuid>,
    pub kind: String,
    /// Where the file was seen. A label for a reviewer; never a key.
    pub repository_path: String,
    pub proposed_title: Option<String>,
    /// The incoming markdown in authored form. `None` only for a deletion,
    /// which proposes no text.
    pub incoming_body: Option<String>,
    pub base_revision_id: Option<uuid::Uuid>,
    pub app_revision_id: Option<uuid::Uuid>,
    pub also_changed_in_app: bool,
    pub status: String,
    pub detected_at: chrono::NaiveDateTime,
    pub decided_at: Option<chrono::NaiveDateTime>,
    pub decided_by: Option<uuid::Uuid>,
    pub applied_revision_id: Option<uuid::Uuid>,
    /// Which entry an accepted proposal for a new entry turned into. Separate
    /// from `lore_entry_id` so that "this was never matched to anything" stays
    /// auditable after acceptance.
    pub created_entry_id: Option<uuid::Uuid>,
}

/// Something that could not be represented in the repository (FR-013, FR-037).
///
/// Rows rather than log lines, because SC-008 requires every fidelity loss to
/// be *enumerated* rather than discovered by the user, and something
/// enumerable must be queryable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreFidelityNote {
    pub id: uuid::Uuid,
    pub connection_id: uuid::Uuid,
    /// `None` for a note about the whole connection — permission flattening,
    /// or that the mirror is public.
    pub lore_entry_id: Option<uuid::Uuid>,
    pub kind: String,
    pub detail: String,
    pub first_seen_at: chrono::NaiveDateTime,
    pub last_seen_at: chrono::NaiveDateTime,
}

/// One attempt to lodge a public withdrawal after a takedown (FR-040b).
///
/// A table rather than a log line because FR-040d requires a failure to reach
/// an administrator without blocking the takedown, and "did we, for this
/// takedown, and if not why" needs an answer a year later.
///
/// `skipped_private` is a recorded outcome rather than an absence, so that "we
/// deliberately did not do this" and "we forgot" never look the same.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreDisassociationNotice {
    pub id: uuid::Uuid,
    pub connection_id: uuid::Uuid,
    pub moderation_action_id: uuid::Uuid,
    pub attempted_at: chrono::NaiveDateTime,
    pub outcome: String,
    pub issue_ref: Option<String>,
    pub failure_reason: Option<String>,
}

// ============================================================================
// Spec 026: content collections. Governed by ADR-069 (the DMCA determination)
// and ADR-070 (the anonymous read path).
// ============================================================================

/// A named set of one world's artifacts (FR-001, FR-003).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Collection {
    pub id: uuid::Uuid,
    pub world_id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub created_by: uuid::Uuid,
    pub updated_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// One artifact's membership in a collection.
///
/// `member_id` is deliberately not a foreign key, and `member_type` is what
/// says which table it points into. The migration carries the full reasoning;
/// the short version is that a member deleted from its world must not make the
/// collection unopenable, which a cascading FK would guarantee it did.
///
/// There is no `disabled` or `restricted` field here on purpose. Both are
/// resolved fresh on every read — see `collections::resolve`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionMember {
    pub id: uuid::Uuid,
    pub collection_id: uuid::Uuid,
    pub member_type: String,
    pub member_id: uuid::Uuid,
    pub sort_order: i32,
    pub added_by: uuid::Uuid,
    pub created_at: chrono::NaiveDateTime,
}

/// The unguessable code by which a collection is reachable (FR-007, FR-008).
///
/// Separate from the collection so one may be shared, revoked and shared again
/// without losing its identity. `revoked` is a soft flag, never a row delete —
/// FR-010 needs a revoked link to render a distinct "no longer available"
/// state, which a deleted row could not distinguish from a code that never
/// existed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionShare {
    pub id: uuid::Uuid,
    pub collection_id: uuid::Uuid,
    pub share_code: String,
    pub created_by: uuid::Uuid,
    pub revoked: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Spec 040: one entry in the append-only record of setting changes (FR-008).
///
/// `previous_value`/`new_value` hold the transition rather than the value when
/// `redacted` is true: `set`/`not set`, never a credential and never a
/// fragment of one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceSettingChange {
    pub id: uuid::Uuid,
    pub key: String,
    pub previous_value: Option<String>,
    pub new_value: Option<String>,
    pub redacted: bool,
    pub changed_by: Option<uuid::Uuid>,
    pub changed_at: chrono::NaiveDateTime,
    pub source: String,
    /// Shared by every change one Apply made (spec 115); `None` for a one-key write.
    pub change_set_id: Option<uuid::Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewInstanceSettingChange {
    pub id: uuid::Uuid,
    pub key: String,
    pub previous_value: Option<String>,
    pub new_value: Option<String>,
    pub redacted: bool,
    pub changed_by: Option<uuid::Uuid>,
    pub changed_at: chrono::NaiveDateTime,
    pub source: String,
    /// Shared by every change one Apply made (spec 115); `None` for a one-key write.
    pub change_set_id: Option<uuid::Uuid>,
}

/// A terms-of-service dispute or a privacy request.
///
/// Sibling to `ContentModerationAction` rather than a variant of it: a DMCA
/// case carries statutory elements and disables content, and neither of those
/// is true here. See the migration for the argument.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegalEnquiry {
    pub id: uuid::Uuid,
    pub kind: String,
    pub submitter_name: String,
    pub submitter_contact: String,
    pub subject: String,
    pub body: String,
    pub status: String,
    pub submitted_by: Option<uuid::Uuid>,
    pub created_at: chrono::NaiveDateTime,
    pub handled_by: Option<uuid::Uuid>,
    pub handled_at: Option<chrono::NaiveDateTime>,
    pub resolution_note: Option<String>,
}

/// Spec 039 / ADR-076: one person, one moment, one version, one act.
///
/// Note what this struct does **not** have: no `updated_at`, and no update
/// shape anywhere in the tree. A record somebody can revise is not a record.
/// The single mutation permitted is `attestation::redact_for_deleted_account`,
/// which nulls `subject_username` and changes nothing else (FR-010, FR-037).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attestation {
    pub id: uuid::Uuid,
    /// `'share'` or `'operator'`, mirrored by a CHECK constraint.
    pub purpose: String,
    /// No foreign key to `users`: this record outlives its subject. See the
    /// migration for the argument.
    pub subject_user_id: uuid::Uuid,
    /// NULL once the account has been deleted. The only field that names a
    /// human.
    pub subject_username: Option<String>,
    pub terms_version_id: String,
    pub publishable_kind: Option<String>,
    pub publishable_id: Option<uuid::Uuid>,
    /// A pointer, not a dependency: revoking or deleting the share leaves this
    /// record standing (FR-007).
    pub share_id: Option<uuid::Uuid>,
    pub world_id: Option<uuid::Uuid>,
    pub attested_at: chrono::NaiveDateTime,
}

/// Something a person was told about their own account (spec 039 FR-028,
/// data-model.md § 6). `kind` plus `payload` is rendered by the client; the
/// words are deliberately not stored.
#[derive(Debug, Clone)]
pub struct AccountNotice {
    pub id: uuid::Uuid,
    /// No foreign key; account deletion removes these explicitly.
    pub account_id: uuid::Uuid,
    pub kind: String,
    pub subject_ref: Option<serde_json::Value>,
    pub payload: Option<serde_json::Value>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub read_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// A termination window (spec 039 US7, data-model.md § 5) — the only stored
/// piece of an account's standing.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountTermination {
    pub id: uuid::Uuid,
    /// No foreign key: the row outlives the account.
    pub account_id: uuid::Uuid,
    pub opened_at: chrono::DateTime<chrono::Utc>,
    pub deletion_due_at: chrono::DateTime<chrono::Utc>,
    pub strike_count_at_open: i32,
    pub requires_human: bool,
    /// False only for the instance's last administrator (FR-039).
    pub disables_account: bool,
    pub appeal_state: String,
    pub appeal_statement: Option<String>,
    pub appeal_filed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub appeal_resolved_at: Option<chrono::DateTime<chrono::Utc>>,
    pub appeal_resolved_by: Option<uuid::Uuid>,
    pub appeal_note: Option<String>,
    pub closed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub closed_reason: Option<String>,
}
