import type { Disclosed } from "@/engine/sdk/Disclosed";
import type { ResourceDefinition } from "@/engine/sdk/ResourceDefinition";

export type EngineCommandSource = "bevy" | "ui" | "sync";

export type WorldToken = {
  id: string;
  x: number;
  y: number;
  z: number;
  label?: string;
  /**
   * Playtest 2026-09-10 P7: the name is hidden from players. Only a Game
   * Master's client is ever sent such a name; the engine draws it dimmed.
   */
  nameHidden?: boolean;
  // Spec 004: canvas-native resize/rotate + per-player ownership.
  rotation?: number;
  scale?: number;
  ownerUserId?: string | null;
  isPrimary?: boolean;
  photoUrl?: string | null;
  /**
   * What the token represents, deciding the colour the engine draws it in
   * when it carries no art. Optional because older payloads predate it; the
   * engine treats a missing value as `character`.
   */
  tokenType?: string | null;
  /**
   * Attribute scores, keyed by the active system's own identifiers.
   *
   * Optional because most token events are positional and carry no sheet,
   * and because a system may declare no attributes at all — both of which
   * mean "leave this alone" rather than "clear it".
   */
  attributes?: Record<string, number> | null;
  /**
   * Spec 067: the conditions the token's character is under, for the engine
   * to draw a marker for each. Optional like `attributes`: absent means
   * "leave them alone", an empty list clears them.
   */
  conditions?: {
    id: string;
    glyph: string;
    color: string;
    /** Spec 126 (R4): a levelled condition's level, drawn as pips. */
    level?: number | null;
    /** Spec 126 (R4): the held conditions that imply it, by id. */
    implied?: string[];
  }[];
  /**
   * Where the token stands and what it is, as the server read it: the scene
   * and level, its character, and whether it is that character (spec 046).
   * The panels read these from the store rather than fetching their own
   * copy. Optional because the engine's own moves carry only the transform,
   * and the store merges a move into the token as it stands.
   */
  sceneId?: string;
  levelId?: string;
  actorId?: string | null;
  linked?: boolean;
};

export type DoorState = "none" | "open" | "closed";

// Confirmed wall state, as it exists in the world store (mirrors the
// server's Wall/GraphQLWall shape once a create/update has round-tripped).
export type WorldWall = {
  id: string;
  sceneId: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  blocksVision: boolean;
  blocksMovement: boolean;
  doorState: DoorState;
  /**
   * Spec 030: who may change the state.
   *
   * Optional so a payload written before this existed still constructs — and
   * `false` is what every wall was, so a stale sender keeps working.
   */
  locked?: boolean;
  /** Spec 030: not drawn for players until revealed. */
  secret?: boolean;
};

// Confirmed light source state, as it exists in the world store (mirrors
// the server's LightSource/GraphQLLightSource shape once a create/update
// has round-tripped).
export type WorldLight = {
  id: string;
  sceneId: string;
  x: number;
  y: number;
  /** The dim reach: how far the light reaches at all, in world units. */
  radius: number;
  /** The bright reach, in world units (spec 045 FR-061). */
  brightRadius: number;
  intensity: number;
  color: string | null;
  attachedTokenId: string | null;
  castsShadows: boolean;
};

export type ShapeKind = "stroke" | "rect" | "ellipse" | "line" | "text";

// Confirmed shape state, as it exists in the world store (mirrors the
// server's Shape/GraphQLShape shape once a create/update has
// round-tripped). `geometry` and `style` are opaque JSON blobs — the
// engine (Bevy) interprets `geometry`'s contents per `kind`; this store
// never inspects them.
export type WorldShape = {
  id: string;
  sceneId: string;
  kind: ShapeKind;
  geometry: Record<string, unknown>;
  text: string | null;
  style: Record<string, unknown> | null;
  visibleToPlayers: boolean;
  /**
   * Spec 082: who drew it. The engine lets a player edit only the shapes
   * whose creator they are; the server enforces the same rule.
   */
  createdBy: string | null;
};

export type WorldState = {
  worldId: string;
  tokens: Record<string, WorldToken>;
  selectedTokenId: string | null;
  /**
   * The full selection, topmost first, when a click resolved to a stack.
   * `selectedTokenId` is always its first element, so single-selection
   * consumers can keep reading that and ignore this entirely.
   */
  selectedTokenIds: string[];
  /**
   * The whole pile under the press that made the selection, topmost first.
   *
   * The same as `selectedTokenIds` until the stack picker chooses: a press
   * on the pile then selects the chosen token alone, but the pile is still
   * there, and a double-click on it must still ask which one.
   */
  stackTokenIds: string[];
  walls: Record<string, WorldWall>;
  selectedWallId: string | null;
  lights: Record<string, WorldLight>;
  selectedLightId: string | null;
  shapes: Record<string, WorldShape>;
  selectedShapeId: string | null;
  /**
   * Spec 085: every wall, light and shape selected together, in the order
   * they were taken. Each kind's `selected…Id` is its first element, so a
   * tool that knows one at a time keeps working.
   */
  selectedWallIds: string[];
  selectedLightIds: string[];
  selectedShapeIds: string[];
};

/**
 * Spec 085: the engine stamps every change it sends for a group with one id
 * and the count it sent, so the answers can be tallied into one message.
 */
export type GroupStamp = {
  id: string;
  /** How many changes were sent, each of which will be answered. */
  size: number;
  /** Members the board held back itself, never sent (spec 085 FR-013). */
  refused?: number;
};

/** Spec 085: hide walls from the table, or show them again. */
export type SetWallsHiddenCommand = {
  type: "set_walls_hidden";
  wallIds: string[];
  hidden: boolean;
};

/** Spec 085: what the engine's box or shift-click left selected. */
export type SelectGroupCommand = {
  type: "select_group";
  tokenIds: string[];
  wallIds: string[];
  lightIds: string[];
  shapeIds: string[];
};

/** The Select bar's Delete: forwarded to the engine, which emits the deletes. */
export type DeleteGroupCommand = { type: "delete_group" };

export type SetWorldCommand = {
  type: "set_world";
  worldId: string;
};

// Switching scenes (SceneSwitcher) re-points the engine's background
// sprite at the newly-selected scene's imported map art (or clears it, if
// that scene has none). This is engine-signaling only — WorldState
// doesn't track it, `bindWorldStore`'s generic forwarder relays it to the
// engine's `set_scene_background` command the same way every other
// WorldCommand is relayed.
export type SetSceneBackgroundCommand = {
  type: "set_scene_background";
  backgroundImagePath: string | null;
  width: number;
  height: number;
  worldId?: string;
};

// The scene's grid — the lattice the engine snaps tokens to, measures
// movement in, and draws the overlay from. Sent alongside
// `set_scene_background` on every scene change, because the two must agree:
// an imported map's `pixels_per_grid` is what makes the drawn grid line up
// with the art beneath it. Engine-signaling only, like the background above.
export type SetSceneGridCommand = {
  type: "set_scene_grid";
  /** The scene's raw `gridType` ("square" | "hex" | "gridless"). */
  gridType: string;
  /** The scene's `gridSize` — centre-to-centre cell spacing in world units. */
  size: number;
  /** The map's extent. Given both, the engine anchors the grid to the map's
   * corner so it lands on the grid painted on the art. */
  mapWidth?: number;
  mapHeight?: number;
  /** Defaults to the world origin, where the background sprite is centred. */
  originX?: number;
  originY?: number;
  visible?: boolean;
};

// Emitted by the engine alongside `select_token` when a click resolves to
// one or more tokens. `select_token` still carries the primary, so existing
// single-selection consumers are untouched; this carries the whole stack,
// topmost first, for callers that understand stacking.
export type SelectTokensCommand = {
  type: "select_tokens";
  /** Topmost first. Empty means the click landed on empty canvas. */
  tokenIds: string[];
  /**
   * The whole pile under the press, topmost first, when it is more than
   * what was selected. Absent means the pile is `tokenIds`.
   */
  stackIds?: string[];
};

export type UpsertTokenCommand = {
  type: "upsert_token";
  token: WorldToken;
  /**
   * Spec 045 US2: the route this move took, when the move had one.
   *
   * On the command rather than on `WorldToken` because it describes *this
   * move*, not the token — a token does not have a path, it took one. A
   * committed route carries its cells; a drag and a single step carry
   * nothing, and the server judges the straight line instead, which is what
   * they are.
   */
  path?: { x: number; y: number }[];
  group?: GroupStamp;
};

export type RemoveTokenCommand = {
  type: "remove_token";
  tokenId: string;
  /** Spec 085: one of a group's deletes, as the engine sends a GM's Delete. */
  group?: GroupStamp;
};

// Spec 029: a token's resources, already reduced by the server to what this
// viewer may see. The shapes come from `@/engine/sdk`, which is generated from
// the Rust definitions — a hand-written mirror here is exactly what that
// generation exists to replace.
export type SetTokenStatusCommand = {
  type: "set_token_status";
  tokenId: string;
  resources: {
    definition: ResourceDefinition;
    disclosed: Disclosed;
  }[];
};

export type ClearTokenStatusCommand = {
  type: "clear_token_status";
  tokenId: string;
};

// Spec 004 (US2, T020): the engine emits this whenever a token is
// selected/deselected on the canvas (mirroring `select_wall`'s identical
// convention), so `TokenTool.tsx`'s resize/rotate panel knows which token
// (if any) to show controls for.
export type SelectTokenCommand = {
  type: "select_token";
  tokenId: string | null;
};

// Confirmed wall upsert/remove: dispatched once a wall's state is known
// (after a successful mutation response, or after a world_events NOTIFY
// refetch). Consumed by the reducer and forwarded to the engine the same
// way upsert_token/remove_token are.
export type UpsertWallCommand = {
  type: "upsert_wall";
  wall: WorldWall;
};

export type RemoveWallCommand = {
  type: "remove_wall";
  wallId: string;
};

export type SelectWallCommand = {
  type: "select_wall";
  wallId: string | null;
};

export type WallFieldChanges = Partial<{
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  blocksVision: boolean;
  blocksMovement: boolean;
  doorState: DoorState;
}>;

// Wall *intents*: requests to create/update/delete a wall that have not
// yet round-tripped the server. These can originate from the UI (the
// WallTool property panel) or from the Bevy engine (in-canvas drawing/
// editing, per the engine's apply_world_command contract). A subscriber
// in engine/world/sync/walls.ts turns these into GraphQL mutation calls
// and, on success, dispatches the confirmed upsert_wall/remove_wall
// commands above.
export type CreateWallCommand = {
  type: "create_wall";
  wall: {
    x1: number;
    y1: number;
    x2: number;
    y2: number;
    blocksVision: boolean;
    blocksMovement: boolean;
    doorState: DoorState;
  };
  worldId?: string;
};

export type UpdateWallCommand = {
  type: "update_wall";
  wallId: string;
  changes: WallFieldChanges;
  worldId?: string;
  group?: GroupStamp;
};

export type DeleteWallCommand = {
  type: "delete_wall";
  wallId: string;
  worldId?: string;
  group?: GroupStamp;
};

// Confirmed light upsert/remove: dispatched once a light's state is known
// (after a successful mutation response, or after a world_events NOTIFY
// refetch). Consumed by the reducer and forwarded to the engine the same
// way upsert_wall/remove_wall are.
export type UpsertLightCommand = {
  type: "upsert_light";
  light: WorldLight;
};

export type RemoveLightCommand = {
  type: "remove_light";
  lightId: string;
};

export type SelectLightCommand = {
  type: "select_light";
  lightId: string | null;
};

export type LightFieldChanges = Partial<{
  x: number;
  y: number;
  radius: number;
  brightRadius: number;
  intensity: number;
  color: string | null;
  attachedTokenId: string | null;
  castsShadows: boolean;
}>;

// Light *intents*: requests to create/update/delete a light source that
// have not yet round-tripped the server. These can originate from the UI
// (the LightingTool property panel) or from the Bevy engine (in-canvas
// placement/editing, per the engine's apply_world_command contract). A
// subscriber in engine/world/sync/lights.ts turns these into GraphQL
// mutation calls and, on success, dispatches the confirmed
// upsert_light/remove_light commands above.
export type CreateLightCommand = {
  type: "create_light";
  light: {
    x: number;
    y: number;
    radius: number;
    /** Omitted, half of `radius`, as the server stores it (FR-062). */
    brightRadius?: number;
    intensity: number;
    color: string | null;
    attachedTokenId: string | null;
    castsShadows: boolean;
  };
  worldId?: string;
};

export type UpdateLightCommand = {
  type: "update_light";
  lightId: string;
  changes: LightFieldChanges;
  worldId?: string;
  group?: GroupStamp;
};

export type DeleteLightCommand = {
  type: "delete_light";
  lightId: string;
  worldId?: string;
  group?: GroupStamp;
};

// Confirmed shape upsert/remove: dispatched once a shape's state is known
// (after a successful mutation response, or after a world_events NOTIFY
// refetch). Consumed by the reducer and forwarded to the engine the same
// way upsert_wall/remove_wall does for walls.
export type UpsertShapeCommand = {
  type: "upsert_shape";
  shape: WorldShape;
};

export type RemoveShapeCommand = {
  type: "remove_shape";
  shapeId: string;
};

export type SelectShapeCommand = {
  type: "select_shape";
  shapeId: string | null;
};

export type ShapeFieldChanges = Partial<{
  geometry: Record<string, unknown>;
  text: string | null;
  style: Record<string, unknown> | null;
  visibleToPlayers: boolean;
}>;

// Shape *intents*: requests to create/update/delete a shape that have not
// yet round-tripped the server. These can originate from the UI (the
// ShapeTool toolbar/style panel) or from the Bevy engine (in-canvas
// drawing, per the engine's apply_world_command contract). A subscriber
// in engine/world/sync/shapes.ts turns these into GraphQL mutation calls
// and, on success, dispatches the confirmed upsert_shape/remove_shape
// commands above.
export type CreateShapeCommand = {
  type: "create_shape";
  shape: {
    kind: ShapeKind;
    geometry: Record<string, unknown>;
    text?: string | null;
    style?: Record<string, unknown> | null;
    visibleToPlayers: boolean;
  };
  worldId?: string;
};

export type UpdateShapeCommand = {
  type: "update_shape";
  shapeId: string;
  changes: ShapeFieldChanges;
  worldId?: string;
  group?: GroupStamp;
};

export type DeleteShapeCommand = {
  type: "delete_shape";
  shapeId: string;
  worldId?: string;
  group?: GroupStamp;
};

// Spec 082: the Game Master clears a scene's drawings — every one, or only
// the named creators'. An intent like the three above, but with no
// optimistic half: the drawings leave when the server's `deleted` events
// arrive, so there is nothing to roll back.
export type ClearShapesCommand = {
  type: "clear_shapes";
  sceneId: string;
  createdBy?: string[];
  worldId?: string;
};

// Spec 002 (US3): a pasted (or, latently, migrated-background) canvas
// image asset. Not tracked in WorldState (no reducer case — see
// store.ts's default case) since nothing currently reads a
// canvas-image-asset slice of store state; bindWorldStore's generic
// forwarder still relays this to the engine's apply_world_command the
// same way create_wall/etc. intents are, which is all spawning the
// placed-image sprite needs (crates/thunderforge-engine/src/systems/background.rs's
// sync_placed_canvas_images).
export type UpsertCanvasImageAssetCommand = {
  type: "upsert_canvas_image_asset";
  assetId: string;
  path: string;
  x: number;
  y: number;
  width: number;
  height: number;
};

export type RemoveCanvasImageAssetCommand = {
  type: "remove_canvas_image_asset";
  assetId: string;
};

// Spec 030: interactive elements.
//
// Confirmed state, dispatched after the server answered — the same shape as
// upsert_wall/remove_wall and for the same reason: the engine draws what is
// known, and the store is where "known" is decided.
export type UpsertInteractiveCommand = {
  type: "upsert_interactive";
  interactive: WorldInteractive;
};

export type RemoveInteractiveCommand = {
  type: "remove_interactive";
  interactiveId: string;
};

/**
 * Run an effect the server has already permitted.
 *
 * Not an intent: by the time this is dispatched, `activateInteractive` has
 * returned `performed`. The engine applies it locally so the change is visible
 * immediately rather than a round trip later, and is never a second authority
 * on whether it was allowed (ADR-054).
 */
export type DispatchInteractionCommand = {
  type: "dispatch_interaction";
  interactiveId: string;
  effectId: string;
  effectConfig: Record<string, unknown> | null;
};

/**
 * Whether movement counts as play (FR-032).
 *
 * A Game Master dragging a token while preparing a scene and one dragging it
 * during play are the same gesture, so the engine has to be told which it is
 * rather than guessing. It defaults to preparation: a trigger that fired while
 * nobody was looking has already spent itself, and a table has no undo for
 * that.
 */
export type SetScenePlayingCommand = {
  type: "set_scene_playing";
  playing: boolean;
};

/**
 * A scene's baseline light (playtest 2026-09-10 P9) — the engine's
 * `set_ambient_light`. Bright draws no darkness at all; dim and dark draw the
 * darkness layer, with light pools cut out of it and wall shadows cast back
 * into them.
 */
export type SetAmbientLightCommand = {
  type: "set_ambient_light";
  level: "bright" | "dim" | "dark";
  color?: string;
};

/**
 * The table's clock (spec 099 US5) — the engine's `set_time_of_day`. An hour
 * gives the scene a clock whose darkness follows the daylight curve, eased
 * over `overSecs` when given; `null` takes the clock away, and the scene's
 * ambient light rules again.
 */
export type SetTimeOfDayCommand = {
  type: "set_time_of_day";
  hour: number | null;
  overSecs?: number;
};

/**
 * How far one token sees, as its game system declares it (spec 045 US6) — the
 * engine's `set_token_vision`.
 *
 * World units, resolved by the server: a client is never asked to work out
 * what "60 feet" is worth on this scene's grid, because every client would
 * have to reach the same answer and none of them holds the manifest.
 */
export type SetTokenVisionCommand = {
  type: "set_token_vision";
  tokenId: string;
  darkvision: number;
};

/**
 * The light one token carries, as its game system declares it (spec 045
 * FR-061, FR-064) — the engine's `set_carried_light`.
 *
 * Owner decision 2026-09-14: a carried light is a light attached to its
 * token, not part of how the token sees. The engine keeps it among the
 * scene's lights, so a torch lights the room for everyone at the table, casts
 * shadows like any other light and moves with its token. World units, resolved
 * by the server, like `darkvision`. Zero for both takes the light away.
 */
export type SetCarriedLightCommand = {
  type: "set_carried_light";
  tokenId: string;
  bright: number;
  dim: number;
};

/**
 * How many squares a side one token fills, and whether it snaps (spec 046
 * FR-031, contract §5) — the engine's `set_token_grid`.
 *
 * Resolved by the server from the creature's size (`tokenGrid`); `1` for a
 * token the server leaves out. Snapping, hit-testing, keyboard moves,
 * nameplates and bars all follow it.
 */
export type SetTokenGridCommand = {
  type: "set_token_grid";
  tokenId: string;
  footprint: number;
  /** Unchanged: the engine's default is `true`. */
  snap?: boolean;
};

/**
 * "Look at this creature" (owner decision 2026-09-15) — the engine's
 * `focus_token`.
 *
 * A name, not a coordinate. The engine owns the camera and every spatial
 * question this needs answering (Principle I): where the creature is, how many
 * cells it fills, how big the viewport is, and — the one that matters — whether
 * this viewer's board draws it at all. A player who asks to look at a creature
 * they cannot see is refused there, not here; the control is hidden here as
 * well, but a hidden control is chrome and the engine is the rule.
 */
export type FocusTokenCommand = {
  type: "focus_token";
  tokenId: string;
  /**
   * How many cells of surroundings to frame around the creature. Omitted keeps
   * the viewer's own zoom and only moves — which is what a plain locate does.
   * Counted *around* the creature by the engine, so a Large one does not eat
   * the context.
   */
  surroundCells?: number;
  /**
   * Land in one frame instead of gliding. True for a viewer who asked for
   * `prefers-reduced-motion`: they are owed the destination, not the journey.
   */
  immediate?: boolean;
};

/** One interactive, in the shape the engine's command boundary expects. */
export type WorldInteractive = {
  id: string;
  subjectKind: string;
  subjectRef: string | null;
  geometry: unknown | null;
  effectId: string | null;
  effectConfig: Record<string, unknown> | null;
  trigger: string;
  canActivate: boolean;
  fireMode: string | null;
  fired: boolean;
};

export type WorldCommand =
  | SetWorldCommand
  | SetSceneBackgroundCommand
  | SetSceneGridCommand
  | SetAmbientLightCommand
  | SetTimeOfDayCommand
  | SetTokenVisionCommand
  | SetCarriedLightCommand
  | SetTokenGridCommand
  | FocusTokenCommand
  | UpsertTokenCommand
  | RemoveTokenCommand
  | SetTokenStatusCommand
  | ClearTokenStatusCommand
  | SelectTokenCommand
  | SelectTokensCommand
  | UpsertWallCommand
  | RemoveWallCommand
  | SelectWallCommand
  | CreateWallCommand
  | UpdateWallCommand
  | DeleteWallCommand
  | UpsertLightCommand
  | RemoveLightCommand
  | SelectLightCommand
  | CreateLightCommand
  | UpdateLightCommand
  | DeleteLightCommand
  | UpsertShapeCommand
  | RemoveShapeCommand
  | SelectShapeCommand
  | CreateShapeCommand
  | UpdateShapeCommand
  | DeleteShapeCommand
  | ClearShapesCommand
  | UpsertCanvasImageAssetCommand
  | RemoveCanvasImageAssetCommand
  | UpsertInteractiveCommand
  | RemoveInteractiveCommand
  | DispatchInteractionCommand
  | SetScenePlayingCommand
  | SetWallsHiddenCommand
  | SelectGroupCommand
  | DeleteGroupCommand;

export type WorldStoreEvent = {
  command: WorldCommand;
  state: WorldState;
  source: EngineCommandSource;
};

export type WorldStoreSubscriber = (event: WorldStoreEvent) => void;
