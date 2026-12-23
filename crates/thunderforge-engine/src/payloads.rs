//! The engine's own state slots, its marker components, and every JSON
//! payload the host sends in or reads out.

use super::*;

pub(crate) static ENGINE_STARTED: AtomicBool = AtomicBool::new(false);
pub(crate) static EVENT_CALLBACK: OnceLock<Mutex<Option<Function>>> = OnceLock::new();
pub(crate) static EXTERNAL_COMMANDS: OnceLock<Mutex<Vec<ExternalCommand>>> = OnceLock::new();
/// Latest engine performance counters, mirrored out of the ECS.
///
/// A mirror rather than a direct query because `App::run()` takes ownership of
/// its `World` and never returns on wasm — there is no handle left to read
/// from. A system inside the schedule writes here each frame, and
/// `engine_stats()` below reads it.
pub(crate) static ENGINE_STATS: OnceLock<Mutex<EngineStatsSnapshot>> = OnceLock::new();

pub(crate) const ARENA_WIDTH: f32 = 1280.0;
pub(crate) const ARENA_HEIGHT: f32 = 720.0;
pub(crate) const PLAYER_SPEED: f32 = 320.0;
pub(crate) const TOKEN_SIZE: Vec2 = Vec2::new(96.0, 96.0);

#[derive(Component)]
pub(crate) struct PlayerToken;

/// Every token carries a `ViewportCull`, so the plugins that draw a token's
/// furniture can ask one question of any token without caring which path
/// spawned it (`plugins/token_culling.rs`).
#[derive(Component)]
#[require(crate::plugins::token_culling::ViewportCull)]
pub(crate) struct TokenIdentity(pub(crate) String);

#[derive(Resource, Default)]
pub(crate) struct ActiveWorld(pub(crate) String);

/// Which entity is drawing which token id.
///
/// `pub(crate)` so the scene-transition plugin can drop the whole map when a
/// scene is unloaded (spec 031 FR-018). Despawning the entities without
/// clearing this would leave the map pointing at dead entities, and the next
/// `upsert_token` for a reused id would update nothing.
#[derive(Resource, Default)]
pub(crate) struct TokenEntities(pub(crate) HashMap<String, Entity>);

impl TokenEntities {
    /// Forget every token id, for a scene that is no longer on the canvas.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Resource)]
pub(crate) struct LastPlayerSent(pub(crate) Vec2);

// Fields aren't read yet — grid rendering doesn't consult this resource
// today, but the value is inserted at startup ahead of that wiring landing.
#[allow(dead_code)]
#[derive(Resource, Clone, Debug)]
pub(crate) struct GridConfig {
    pub(crate) grid_size: f32,
    pub(crate) grid_type: String, // "square" or "hex"
}

impl Default for GridConfig {
    fn default() -> Self {
        Self {
            grid_size: 32.0,
            grid_type: "square".to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WorldTokenPayload {
    pub(crate) id: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) z: f32,
    /// The token's name, drawn above it (`plugins/nameplate.rs`) — applied on
    /// every update, not only when the token first appears.
    pub(crate) label: Option<String>,
    /// Playtest 2026-09-10 P7: the name is hidden from players. Only a Game
    /// Master's client is ever sent such a name — the server withholds it
    /// from everyone else — and it is drawn dimmed. Absent means shown.
    #[serde(default, rename = "nameHidden")]
    pub(crate) name_hidden: bool,
    // Spec 004 (US2): resize/rotate. Optional so the pre-existing
    // position-only `upsert_token` events (e.g. the WASD demo token, or a
    // plain drag that doesn't touch either) keep working unchanged —
    // `None` means "don't touch this token's current scale/rotation",
    // mirroring the server's own `TokenUpdate` partial-update semantics.
    #[serde(default)]
    pub(crate) rotation: Option<f32>,
    #[serde(default)]
    pub(crate) scale: Option<f32>,
    /// Token art. Carried end-to-end by the server (`tokens.photo_url`)
    /// and the web client (`WorldToken.photoUrl`) since spec 004, and
    /// ignored here until now — every token rendered as the same flat blue
    /// swatch no matter what art was set on it.
    ///
    /// `None` keeps that swatch, so every existing payload — the WASD demo
    /// token, a plain drag — behaves exactly as before.
    ///
    /// The art is fitted inside the token's grid footprint rather than
    /// stretched to it (`systems/token_grid::size_tokens_to_grid`), because
    /// almost no real token art is square.
    #[serde(default, rename = "photoUrl")]
    pub(crate) photo_url: Option<String>,
    /// Token art as the image itself: a base64 PNG (or WebP) the host drew a
    /// moment ago and never put at a URL — a hero built on the page, a
    /// portrait painted in a canvas. `photoUrl` is for art that has an
    /// address; this is for art that has none yet.
    ///
    /// Wins over `photoUrl` when both are sent. Decoded once, on the update
    /// that carries it; a later positional update without it leaves the art
    /// alone, like `photoUrl`. Bytes that do not decode keep the previous art
    /// and log why.
    #[serde(default, rename = "photoData")]
    pub(crate) photo_data: Option<String>,
    /// What this token represents, deciding the colour it is drawn in when
    /// it has no art.
    ///
    /// Until this existed, a player character, a hostile NPC, the cart they
    /// were escorting and a barrel all rendered in the same blue, and the
    /// only way to tell them apart was to click one.
    ///
    /// `None` — an older payload — keeps the character colour, so nothing
    /// that worked before changes.
    #[serde(default, rename = "tokenType")]
    pub(crate) token_type: Option<String>,
    /// The actor's attribute scores, keyed by the system's own identifiers.
    ///
    /// Optional because most `upsert_token` events are positional and carry
    /// no sheet at all, and because a system may declare no attributes —
    /// both of which mean "leave this alone" rather than "clear it".
    #[serde(default)]
    pub(crate) attributes: Option<std::collections::BTreeMap<String, i32>>,
    /// The conditions the token's character is under, in the order to draw
    /// them (spec 067 Story 4, `plugins/condition_markers.rs`).
    ///
    /// Optional for the reason `attributes` is: a positional update says
    /// nothing about conditions, which means "leave them alone". An empty
    /// list is the one that clears them.
    #[serde(default)]
    pub(crate) conditions: Option<Vec<ConditionPayload>>,
    /// Spec 096: the host says this token is down (greyed under a skull)
    /// or up. Absent leaves it as it was, the way `conditions` does.
    #[serde(default)]
    pub(crate) defeated: Option<bool>,
    /// Who owns the token (spec 085): a player's box takes only their own.
    ///
    /// Three states, because a positional update says nothing about the
    /// owner: absent keeps the owner the engine has, `null` clears it, and a
    /// user id sets it.
    #[serde(default, rename = "ownerUserId", deserialize_with = "absent_or_null")]
    pub(crate) owner_user_id: Option<Option<String>>,
}

/// A field that was sent, as `Some` — its value `null` or not. With
/// `#[serde(default)]`, a field that was not sent stays `None`.
fn absent_or_null<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

/// One condition as the board draws it: an identifier and its marker. The
/// glyph and colour are names from the host's lists, not a ruleset's.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ConditionPayload {
    pub(crate) id: String,
    pub(crate) glyph: String,
    pub(crate) color: String,
    /// Spec 126 (R4): a levelled condition's level, drawn as pips.
    #[serde(default)]
    pub(crate) level: Option<u8>,
}

/// The colour a token is drawn in when it carries no art.
///
/// The kind and its appearance are decided together in
/// `thunderforge_canvas_core::token_kind`, where the palette is tested for
/// separation in lightness as well as hue — four colours that look distinct
/// to whoever picked them can collapse into two for a viewer with a red-green
/// deficiency, and a battle map is a bad place to discover that.
///
/// An unknown or absent kind falls back to `Character` rather than refusing
/// to draw: a token you cannot see is worse than a token wearing the wrong
/// colour, and the server already rejects unknown kinds on the way in, so
/// reaching this fallback means an older payload rather than bad data.
pub(crate) fn token_kind_color(token_type: &Option<String>) -> Color {
    let kind = token_type
        .as_deref()
        .and_then(TokenKind::from_stored)
        .unwrap_or_default();
    let (r, g, b) = kind.fill();
    Color::srgb(r, g, b)
}

/// One resource on one token, as the server resolved it for this viewer.
///
/// `disclosed` is the tagged union from `thunderforge-canvas-core`, so the
/// payload carries exactly the one field its state permits — an
/// over-disclosing message does not deserialize.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StatusResourcePayload {
    pub definition: ResourceDefinition,
    pub disclosed: Disclosed,
}

/// Confirmed/authoritative wall state from the server (T008), matching
/// the `upsert_wall` inbound command's `wall` payload shape.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WorldWallPayload {
    pub(crate) id: String,
    pub(crate) x1: f32,
    pub(crate) y1: f32,
    pub(crate) x2: f32,
    pub(crate) y2: f32,
    #[serde(rename = "blocksVision")]
    pub(crate) blocks_vision: bool,
    #[serde(rename = "blocksMovement")]
    pub(crate) blocks_movement: bool,
    #[serde(rename = "doorState")]
    pub(crate) door_state: String,
    /// Spec 030. Absent in an older payload, and `false` is what every wall
    /// was before this existed — so a stale sender keeps working rather than
    /// producing a wall the engine refuses.
    #[serde(default)]
    pub(crate) locked: bool,
    #[serde(default)]
    pub(crate) secret: bool,
}

/// Confirmed/authoritative light state from the server (T036-T040),
/// matching the `upsert_light` inbound command's `light` payload shape.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WorldLightPayload {
    pub(crate) id: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    /// The dim reach: how far the light reaches at all.
    pub(crate) radius: f32,
    /// The bright reach (spec 045 FR-061). Absent from a sender that predates
    /// it, which draws the light as it always was: bright to half its radius.
    #[serde(rename = "brightRadius", default)]
    pub(crate) bright_radius: Option<f32>,
    /// How much the flame wavers, 0 to 1. Absent is a steady light.
    #[serde(default)]
    pub(crate) flicker: Option<f32>,
    pub(crate) intensity: f32,
    pub(crate) color: Option<String>,
    #[serde(rename = "attachedTokenId")]
    pub(crate) attached_token_id: Option<String>,
    #[serde(rename = "castsShadows")]
    pub(crate) casts_shadows: bool,
    /// Lit by night only, with the clock (spec 099 US3).
    #[serde(rename = "byNight", default)]
    pub(crate) by_night: bool,
}

/// Confirmed/authoritative shape state from the server (T053), matching
/// the `upsert_shape` inbound command's `shape` payload shape
/// (contracts/graphql.md's `geometry`/`style` blobs are opaque JSON, so
/// they're kept as raw `serde_json::Value` rather than typed fields).
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WorldShapePayload {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) geometry: Value,
    pub(crate) text: Option<String>,
    pub(crate) style: Option<Value>,
    #[serde(rename = "visibleToPlayers")]
    pub(crate) visible_to_players: bool,
    /// Spec 082: who drew it, so the engine lets a player edit only their
    /// own. Absent from a board that predates it.
    #[serde(rename = "createdBy", default)]
    pub(crate) created_by: Option<String>,
}

/// One interactive, on its way into the engine (spec 030).
///
/// `subjectKind` is the server's own spelling — `prop`, `door`, `region` —
/// mapped here to the engine's spatial categories. That mapping is the seam:
/// the interaction plugin knows a subject is a segment of map geometry and
/// deliberately does not know what a segment means in the fiction.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InteractivePayload {
    pub(crate) id: String,
    pub(crate) subject_kind: String,
    #[serde(default)]
    pub(crate) subject_ref: Option<String>,
    #[serde(default)]
    pub(crate) geometry: Option<serde_json::Value>,
    #[serde(default)]
    pub(crate) effect_id: Option<String>,
    #[serde(default)]
    pub(crate) effect_config: Option<serde_json::Value>,
    /// `click` or `enter`.
    pub(crate) trigger: String,
    #[serde(default)]
    pub(crate) can_activate: bool,
    #[serde(default)]
    pub(crate) fire_mode: Option<String>,
    #[serde(default)]
    pub(crate) fired: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum ExternalCommand {
    SetWorld {
        world_id: String,
    },
    /// Spec 085: delete every member of the group the viewer may delete.
    /// The Select bar's Delete, as the `delete_group` store command.
    DeleteSelection,
    /// The engine sandbox's red and blue demo tokens. Sent by
    /// `apps/engine-sandbox` and nothing else; a world session has none.
    SpawnDemoTokens,
    UpsertToken {
        token: WorldTokenPayload,
    },
    RemoveToken {
        token_id: String,
    },
    /// Spec 029: the resolved, already-entitlement-filtered status for one
    /// token. The engine draws what it is given and cannot widen it — the
    /// coarsening happened on the server, and a value this viewer may not see
    /// never entered the process.
    SetTokenStatus {
        token_id: String,
        resources: Vec<StatusResourcePayload>,
    },
    ClearTokenStatus {
        token_id: String,
    },
    /// Spec 029 FR-022: presentation values come from the application.
    ///
    /// Carries an *override*, not a complete appearance, so an application
    /// that wants a different bar height does not have to restate the whole
    /// palette — and, more importantly, does not silently freeze the rest of
    /// the appearance at whatever the defaults happened to be on the day it
    /// was written.
    SetDisplayAppearance {
        override_values: AppearanceOverride,
    },
    /// Spec 030: one interactive on the active scene, as this viewer knows
    /// it. A player's payload carries less than a Game Master's; the engine
    /// treats an absent effect as "nothing to dispatch locally" rather than as
    /// missing data.
    UpsertInteractive {
        interactive: InteractivePayload,
    },
    RemoveInteractive {
        interactive_id: String,
    },
    /// Spec 030: run an effect the server has already permitted.
    ///
    /// The engine is not a second authority on whether it was allowed — this
    /// exists so the change is visible immediately rather than a round trip
    /// later (ADR-054).
    DispatchInteraction {
        interactive_id: String,
        effect_id: String,
        config: Value,
    },
    /// Spec 030 FR-032: whether movement is play or preparation.
    ///
    /// A Game Master dragging a token in preparation and in play is the same
    /// gesture, so this cannot be inferred and has to be told.
    SetScenePlaying {
        playing: bool,
    },
    UpsertWall {
        wall: WorldWallPayload,
    },
    RemoveWall {
        wall_id: String,
    },
    UpsertLight {
        light: WorldLightPayload,
    },
    RemoveLight {
        light_id: String,
    },
    UpsertShape {
        shape: WorldShapePayload,
    },
    RemoveShape {
        shape_id: String,
    },
    /// Switches the active scene's background image (map import), or
    /// clears it (`path: None`) when the newly active scene has none.
    /// `width`/`height` are the scene's pixel dimensions, already computed
    /// server-side from `Scene.width`/`Scene.height` — this command does
    /// not fetch scene metadata itself.
    SetSceneBackground {
        path: Option<String>,
        width: f32,
        height: f32,
        /// The map by night (spec 099), from `nightImagePath`.
        night_path: Option<String>,
    },
    /// FR-010: whether the local session may author walls/shapes
    /// (`WallPlugin`/`ShapePlugin` gate all authoring input on
    /// `IsGameMaster`). Previously nothing ever sent this — the resource
    /// defaulted to `false` and stayed there for every session, so no GM
    /// could hand-draw a wall or shape through the real app at all. The
    /// frontend now sends this once on scene-owner status becoming known
    /// and whenever it changes (`WorldPage.tsx`).
    SetIsGameMaster {
        is_game_master: bool,
    },
    /// Spec 082: who is looking, by user id. A player may edit only the
    /// shapes whose `created_by` this is. Never synced to other clients.
    SetViewerUser {
        user_id: Option<String>,
    },
    /// Spec 002 (US3): adds or updates one pasted canvas image on the
    /// active scene. `asset_id` is the `CanvasImageAsset.id` from
    /// `uploadCanvasImage`'s response.
    UpsertCanvasImageAsset {
        asset_id: String,
        path: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    RemoveCanvasImageAsset {
        asset_id: String,
    },
    /// Sets the active scene's grid — the lattice everything snaps, measures
    /// and draws against (`resources/grid.rs`). `grid_type` is the server's
    /// raw `scenes.grid_type` string; `size` is its `grid_size`, which for an
    /// imported map is the dd2vtt's own `pixels_per_grid`.
    SetSceneGrid {
        grid_type: String,
        size: f32,
        /// The map's pixel dimensions. When given, the lattice is anchored to
        /// the map's corner so it lands on the grid already painted on the
        /// art — which an origin-anchored lattice only does when the map has
        /// an even number of cells on both axes. Prefer this to `origin_*`.
        map_size: Option<Vec2>,
        origin_x: f32,
        origin_y: f32,
        visible: bool,
        /// The grid's ink; `None` is the default pale line.
        color: Option<Color>,
    },
    /// Sets a token's grid behaviour: how many cells across it is, and whether
    /// it snaps. Tokens are one cell and snapping unless told otherwise.
    ///
    /// `footprint` is in cells and is clamped at half a cell — a Tiny creature.
    /// Below that a token is smaller than the square it stands on and has no
    /// position to snap to.
    SetTokenGrid {
        token_id: String,
        footprint: f32,
        snap: bool,
    },
    /// Sets how the scene talks about distance: how much one cell is worth,
    /// and what that unit is called. 5/"ft" for D&D 5e, 1.5/"m" for a metric
    /// system, 1/"Unit" for an abstract one.
    SetGridUnits {
        per_cell: f32,
        label: String,
    },
    /// Scene-wide snapping switch. Turning it off suspends snapping for every
    /// token without editing any of them; turning it back on restores each
    /// token's own setting.
    SetGridSnap {
        enabled: bool,
    },
    /// Moves and zooms the camera. Any field may be omitted to leave it
    /// alone. `zoom` is world units per screen unit — larger is zoomed *out*.
    SetCamera {
        x: Option<f32>,
        y: Option<f32>,
        zoom: Option<f32>,
    },
    /// Frames a rectangle of world space, centring it and choosing the zoom
    /// that fits it. This is "zoom to fit the map".
    FitCameraTo {
        center_x: f32,
        center_y: f32,
        width: f32,
        height: f32,
        /// Land in one frame instead of gliding, for `prefers-reduced-motion`
        /// (spec 091). Absent means the usual glide.
        immediate: bool,
    },
    /// Puts a token on screen: "look at this creature" (owner decision
    /// 2026-09-15).
    ///
    /// Distinct from `SetCamera`, which takes world coordinates the
    /// application would have to work out for itself, and from `FitCameraTo`,
    /// which frames a rectangle. This names a creature and lets the engine
    /// answer every spatial question about it — where it is, how many cells
    /// it fills, and whether this board draws it at all (Principle I).
    ///
    /// Refused for a viewer who may not see the creature; see
    /// `systems::camera_focus` for the rule and why it is enforced there.
    FocusToken {
        token_id: String,
        /// How many cells of surroundings to frame around the creature, or
        /// `None` to keep the current zoom and only move. Counted *around*
        /// the creature, so a Large one does not eat the context.
        surround_cells: Option<f32>,
        /// Land in one frame rather than gliding — what a viewer who asked
        /// for `prefers-reduced-motion` gets.
        immediate: bool,
    },
    /// Names the token this client's own player may move.
    ///
    /// Distinct from `SetViewerToken`, which is whose eyes the board is drawn
    /// through: a Game Master sees through no token and may still move any of
    /// them, so control and point of view cannot be the same answer.
    ///
    /// `None` means this client controls nothing — a Game Master, or a player
    /// with no token of their own. Until spec 045 the only controlled entity
    /// was the placeholder the engine spawns at startup, so a player's
    /// keyboard moved nothing that existed.
    SetControlledToken {
        token_id: Option<String>,
    },
    /// The application's selection, topmost first; empty clears it.
    ///
    /// Chiefly the stack picker's answer: a click selects a whole pile, the
    /// picker narrows it to one, and until this existed the engine never
    /// heard — it reported `select_token` as malformed and the next press
    /// picked up the whole pile again. Read from either `select_token` (one id
    /// or null) or `select_tokens` (a list).
    SelectTokens {
        token_ids: Vec<String>,
    },
    /// Configures a token's eyes: darkvision range, facing, cone width and
    /// sight limit. Without this a token has unaided, omnidirectional sight —
    /// which means it cannot see anything standing in darkness.
    SetTokenVision {
        token_id: String,
        darkvision: f32,
        /// Facing in radians. `None` sees in all directions.
        facing: Option<f32>,
        /// Cone width in radians. Ignored when `facing` is `None`.
        fov: f32,
        max_range: Option<f32>,
    },
    /// The light a token carries, as its game system declares it (spec 045
    /// FR-061, FR-064), in world units. A light attached to the token — the
    /// owner's decision of 2026-09-14 — so it lights the board for every
    /// seat, is shadowed by its own walls and follows its token. Zero for
    /// both reaches takes the light away.
    SetCarriedLight {
        token_id: String,
        bright: f32,
        dim: f32,
    },
    /// Sets the scene's baseline illumination — daylight outdoors, dark in an
    /// unlit dungeon. This is the floor every light builds on, and what
    /// darkvision is measured against.
    SetAmbientLight {
        level: String,
        color: Option<String>,
        /// How dark the map looks, 0 to 1, overriding the level's own (a
        /// dusk). Absent: the level decides.
        shade: Option<f32>,
    },
    /// Draws the lighting/vision debug overlay: light radii and vision cones.
    SetLightingOverlay {
        enabled: bool,
    },
    /// Turns the renderer self-test on or off (`plugins/render_probe.rs`).
    /// Draws through the gizmo pipeline rather than the sprite pipeline, so
    /// it can tell "the 2D render graph is dead" apart from "sprites
    /// specifically are not drawing".
    SetRenderProbe {
        enabled: bool,
    },
    /// Turns viewport culling of token furniture on or off
    /// (`plugins/token_culling.rs`). On by default; a command so the same
    /// board can be measured both ways in one session.
    SetTokenCulling {
        enabled: bool,
    },
    /// A roll the server has already resolved, to throw on the board (spec
    /// 083, contracts/engine-dice.md). This command only ever tells the dice
    /// plugin what to show, never asks it to decide an outcome (FR-015).
    TriggerDiceRoll {
        roll: DiceRollPayload,
    },
    /// Whether the viewer prefers reduced motion. It applies to the next
    /// throw that starts.
    SetReducedMotion {
        reduced: bool,
    },
    /// The table's hour (spec 099): at once, or over `over_secs`. Hours past
    /// 24 are the next day. `None` takes the clock away.
    SetTimeOfDay {
        hour: Option<f32>,
        over_secs: Option<f32>,
    },
    /// Whether to draw at all (spec 090). Off waits for the next command;
    /// see `plugins/render_pause.rs`.
    SetRendering {
        on: bool,
    },
    /// A line or a roll said as a token (spec 103); see `plugins/speech.rs`.
    Say {
        say: crate::plugins::speech::Say,
    },
    /// Every bubble down at once: the chat is open and being read.
    ClearSpeech,
    /// The CSS px of the canvas that page chrome covers.
    SetViewInsets {
        insets: crate::plugins::speech::ViewInsets,
    },
}

/// A `WorldRoll` as the web fetched it, in its GraphQL field names.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiceRollPayload {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) roller_name: String,
    #[serde(default)]
    pub(crate) label: Option<String>,
    pub(crate) formula: String,
    #[serde(default)]
    pub(crate) bindings: Vec<DiceBindingPayload>,
    pub(crate) result_kind: String,
    pub(crate) result_value: f64,
    #[serde(default)]
    pub(crate) dice: Vec<DiceDiePayload>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct DiceBindingPayload {
    pub(crate) placeholder: String,
    pub(crate) value: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiceDiePayload {
    #[serde(default)]
    pub(crate) sides_kind: String,
    #[serde(default)]
    pub(crate) numeric_sides: Option<u32>,
    /// Spec 128: a die of listed faces, as written.
    #[serde(default)]
    pub(crate) faces: Option<Vec<i64>>,
    #[serde(default)]
    pub(crate) rolls: Vec<i64>,
    #[serde(default)]
    pub(crate) steps: Vec<String>,
    #[serde(default = "kept_by_default")]
    pub(crate) kept: bool,
    pub(crate) final_value: i64,
    /// Spec 128: the die's label, text a player typed.
    #[serde(default)]
    pub(crate) label: Option<String>,
}

fn kept_by_default() -> bool {
    true
}

impl From<DiceRollPayload> for thunderforge_canvas_core::dice_throw::ThrowSpec {
    /// An unknown `sidesKind`, or a `NUMERIC` die with no `numericSides`,
    /// becomes `Numeric(0)`, which plays as a disc showing `finalValue`.
    fn from(roll: DiceRollPayload) -> Self {
        use thunderforge_dice::{ChainStep, DieOutcome, DieSides, ResolutionKind, RollResolution};
        let dice = roll
            .dice
            .into_iter()
            .map(|die| DieOutcome {
                sides: match (die.sides_kind.as_str(), die.numeric_sides) {
                    ("FATE", _) => DieSides::Fate,
                    ("COIN", _) => DieSides::Coin,
                    ("NUMERIC", Some(n)) => DieSides::Numeric(n),
                    ("FACES", _) => DieSides::Faces(die.faces.clone().unwrap_or_default()),
                    _ => DieSides::Numeric(0),
                },
                rolls: if die.rolls.is_empty() {
                    vec![die.final_value]
                } else {
                    die.rolls
                },
                steps: die
                    .steps
                    .iter()
                    .map(|step| match step.as_str() {
                        "EXPLODE" => ChainStep::Explode,
                        "PENETRATE" => ChainStep::Penetrate,
                        "IMPLODE" => ChainStep::Implode,
                        _ => ChainStep::Reroll,
                    })
                    .collect(),
                kept: die.kept,
                final_value: die.final_value,
                label: die.label,
            })
            .collect();
        let kind = match roll.result_kind.as_str() {
            "SUCCESS_COUNT" => ResolutionKind::SuccessCount(roll.result_value.round() as i64),
            _ => ResolutionKind::Total(roll.result_value),
        };
        Self {
            roll_id: roll.id,
            roller: roll.roller_name,
            label: roll.label,
            bindings: roll
                .bindings
                .into_iter()
                .map(|b| (b.placeholder, b.value))
                .collect(),
            resolution: RollResolution {
                formula: roll.formula,
                dice,
                kind,
            },
        }
    }
}

/// Plain-data mirror of `plugins::render_probe::EngineStats`.
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub(crate) struct EngineStatsSnapshot {
    pub frame_time_ms: f64,
    pub fps: f64,
    pub sprites: usize,
    pub tokens: usize,
    /// Tokens whose name and bars are withheld because they are outside the
    /// padded view (`plugins/token_culling.rs`). Always counted in `tokens`
    /// as well: a culled token still exists.
    pub tokens_culled: usize,
    pub lights: usize,
    pub walls: usize,
    pub shadow_quads: usize,
    /// Update ticks since `start()`, monotonic. See `EngineStats::frames` —
    /// the one counter here that reports whether the loop is turning at all,
    /// which is what a caller outside the engine has no other way to ask.
    pub frames: u64,
}

/// Everything currently displayed, keyed by token id.
///
/// Spec 029 FR-021. Mirrored here as each `set_token_status` is applied, so
/// the state can be read back synchronously from JavaScript — an ECS query
/// cannot be run from outside the schedule.
///
/// Two callers, and the second is the reason this is a supported surface
/// rather than a debugging one:
///
/// 1. Tests assert what *would* be drawn without rendering a pixel, which
///    matters because this crate's own tests never execute.
/// 2. The React corner panel reads it, so the engine stays the single source
///    of truth for resolved status and React observes rather than recomputes
///    (Constitution I, ADR-053).
///
/// It is deliberately read-only. A debugging surface that can also mutate
/// state becomes a way to write tests that pass against situations the
/// application cannot reach.
pub(crate) static TOKEN_STATUS: OnceLock<Mutex<BTreeMap<String, Vec<StatusResourcePayload>>>> =
    OnceLock::new();

pub(crate) fn token_status_slot() -> &'static Mutex<BTreeMap<String, Vec<StatusResourcePayload>>> {
    TOKEN_STATUS.get_or_init(|| Mutex::new(BTreeMap::new()))
}
