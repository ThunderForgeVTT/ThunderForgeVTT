import { postGraphQL, postGraphQLTolerating } from "@/api/graphqlClient";
import type { SceneRecord } from "@/types/scene";
import type { Backlink } from "@/api/backlinks";

const SCENE_FIELDS = `
  sceneId
  worldId
  name
  description
  type
  gridSize
  gridType
  width
  height
  backgroundImagePath
  backgroundUrl
  backgroundGridMismatch
  ownerId
  createdAt
  updatedAt
  summaryMarkdown
  summaryRenderedHtml
  hidden
  previewUrl
  ambientLight
  timeOfDay
  backgroundCredit { author licence licenceUrl source catalog shareAlike }
`;

/**
 * Set a scene bright, dim or dark (playtest 2026-09-10 P9). Game Masters only;
 * the server announces the change to everyone showing the scene.
 */
export function updateSceneAmbientLight(
  sceneId: string,
  ambientLight: string,
): Promise<SceneRecord> {
  return postGraphQL<{ updateSceneAmbientLight: SceneRecord }>(
    `
      mutation UpdateSceneAmbientLight($sceneId: UUID!, $ambientLight: String!) {
        updateSceneAmbientLight(sceneId: $sceneId, ambientLight: $ambientLight) {
          ${SCENE_FIELDS}
        }
      }
    `,
    { sceneId, ambientLight },
  ).then((data) => data.updateSceneAmbientLight);
}

/**
 * Set a scene's hour (spec 099 US5), at once or over `overSecs` seconds;
 * `null` takes its clock away. Game Masters only; the server announces it to
 * everyone showing the scene, with the transition, so all of them run it.
 */
export function setSceneTimeOfDay(
  sceneId: string,
  hour: number | null,
  overSecs?: number,
): Promise<SceneRecord> {
  return postGraphQL<{ setSceneTimeOfDay: SceneRecord }>(
    `
      mutation SetSceneTimeOfDay($sceneId: UUID!, $hour: Float, $overSecs: Float) {
        setSceneTimeOfDay(sceneId: $sceneId, hour: $hour, overSecs: $overSecs) {
          ${SCENE_FIELDS}
        }
      }
    `,
    { sceneId, hour, overSecs: overSecs ?? null },
  ).then((data) => data.setSceneTimeOfDay);
}

type ScenesQuery = {
  scenes: SceneRecord[];
};

/**
 * Fetch every scene in a world, for the scene switcher (WorldPage). Each
 * scene carries its own walls/lights/shapes and optional imported
 * background art (`backgroundUrl`) — switching scenes means re-pointing
 * all of that at a different `sceneId`, not just changing a label.
 */
export function getScenes(worldId: string): Promise<SceneRecord[]> {
  return postGraphQL<ScenesQuery>(
    `
      query WorldScenes($worldId: UUID!) {
        scenes(worldId: $worldId) {
          ${SCENE_FIELDS}
        }
      }
    `,
    { worldId },
  ).then((data) => data.scenes);
}

type SceneQuery = {
  scene: SceneRecord | null;
};

/**
 * Spec 022 (FR-001a): fetch one scene by id — the Scene detail gateway's
 * data source. Returns `null` for a stale/missing/hidden-from-this-caller
 * scene id (server-side filtering mirrors `getScenes`, see queries/scene.rs).
 *
 * With one carve-out, which is also why `WorldPage` calls this: a member may
 * read the scene their world is *currently playing*, hidden or not. `hidden`
 * keeps a GM's unfinished prep out of the Scenes table; it was never meant
 * to withhold the map art and grid of the scene everyone is sitting on.
 */
export function getScene(sceneId: string): Promise<SceneRecord | null> {
  return postGraphQL<SceneQuery>(
    `
      query WorldScene($sceneId: UUID!) {
        scene(sceneId: $sceneId) {
          ${SCENE_FIELDS}
        }
      }
    `,
    { sceneId },
  ).then((data) => data.scene);
}

export type CreateSceneInput = {
  worldId: string;
  name: string;
  description?: string;
  gridSize?: number;
  gridType?: string;
  width?: number;
  height?: number;
  /** A shipped base map to start from (`listBaseMaps`); left out, blank. */
  baseMapId?: string | null;
};

type CreateSceneMutation = {
  createScene: SceneRecord;
};

/** The scene was made, but the base map asked for could not be put on it. */
export const SCENE_MAP_FAILED = "SCENE_MAP_FAILED";

export interface CreatedScene {
  scene: SceneRecord;
  /**
   * The scene exists, blank, because its base map could not be applied. The
   * page says so; nothing about the scene itself went wrong, so it is not
   * an error a caller should retry into a second scene.
   */
  mapFailed: boolean;
}

/**
 * Create a new scene in a world (scene owner = the caller, enforced
 * server-side), optionally starting from a shipped base map.
 */
export async function createSceneReporting(
  input: CreateSceneInput,
): Promise<CreatedScene> {
  const { data, notices } = await postGraphQLTolerating<CreateSceneMutation>(
    `
      mutation CreateScene($input: GraphQLCreateSceneInput!) {
        createScene(input: $input) {
          ${SCENE_FIELDS}
        }
      }
    `,
    { input },
    [SCENE_MAP_FAILED],
  );
  return {
    scene: data.createScene,
    mapFailed: notices.includes(SCENE_MAP_FAILED),
  };
}

/**
 * The scene alone. Used by the SceneSwitcher's "New scene" flow — the
 * primary way a GM gets a second map to switch to.
 */
export function createScene(input: CreateSceneInput): Promise<SceneRecord> {
  return createSceneReporting(input).then(({ scene }) => scene);
}

export type UpdateSceneInput = {
  name?: string;
  description?: string;
  gridSize?: number;
  gridType?: string;
  width?: number;
  height?: number;
  /** Spec 022 (FR-005/FR-006): GM-authored Markdown summary source. */
  summaryMarkdown?: string;
};

type UpdateSceneMutation = {
  updateScene: SceneRecord;
};

/** Spec 022: also used by the Scenes section's summary editor
 * (`summaryMarkdown` re-renders `summaryRenderedHtml` server-side). */
export function updateScene(
  sceneId: string,
  input: UpdateSceneInput,
): Promise<SceneRecord> {
  return postGraphQL<UpdateSceneMutation>(
    `
      mutation UpdateScene($sceneId: UUID!, $input: GraphQLUpdateSceneInput!) {
        updateScene(sceneId: $sceneId, input: $input) {
          ${SCENE_FIELDS}
        }
      }
    `,
    { sceneId, input },
  ).then((data) => data.updateScene);
}

type UpdateSceneHiddenMutation = {
  updateSceneHidden: SceneRecord;
};

/** Spec 022 (FR-007): GM/Owner-only, toggles a scene's player-facing visibility. */
export function updateSceneHidden(
  sceneId: string,
  hidden: boolean,
): Promise<SceneRecord> {
  return postGraphQL<UpdateSceneHiddenMutation>(
    `
      mutation UpdateSceneHidden($sceneId: UUID!, $hidden: Boolean!) {
        updateSceneHidden(sceneId: $sceneId, hidden: $hidden) {
          ${SCENE_FIELDS}
        }
      }
    `,
    { sceneId, hidden },
  ).then((data) => data.updateSceneHidden);
}

type LaunchSceneResult = {
  id: string;
  activeSceneId: string | null;
};

type LaunchSceneMutation = {
  launchScene: LaunchSceneResult;
};

/**
 * Spec 022 (FR-002a/FR-002b, ADR-046): GM/Owner-only. Sets the world's
 * server-authoritative active scene and broadcasts the switch to every
 * world member currently in Play — the Scenes section's "Launch" action.
 */
export function launchScene(
  worldId: string,
  sceneId: string,
): Promise<LaunchSceneResult> {
  return postGraphQL<LaunchSceneMutation>(
    `
      mutation LaunchScene($worldId: UUID!, $sceneId: UUID!) {
        launchScene(worldId: $worldId, sceneId: $sceneId) {
          id
          activeSceneId
        }
      }
    `,
    { worldId, sceneId },
  ).then((data) => data.launchScene);
}

/**
 * Spec 105 US5 (T066): the characters with a token in this scene that the
 * reader may see, each with the address of its page.
 */
export async function getSceneAppearing(sceneId: string): Promise<Backlink[]> {
  const data = await postGraphQL<{
    scene: { appearing: Backlink[] } | null;
  }>(
    `
      query SceneAppearing($sceneId: UUID!) {
        scene(sceneId: $sceneId) {
          appearing { kind id title href }
        }
      }
    `,
    { sceneId },
  );
  return data.scene?.appearing ?? [];
}
