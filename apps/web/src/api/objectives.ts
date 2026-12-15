import { postGraphQL } from "@/api/graphqlClient";
import { PLANNED_REWARD_FIELDS, REWARD_GRANT_FIELDS } from "@/api/rewardFields";
import type {
  ObjectiveInput,
  ObjectiveRecord,
  ObjectiveStatus,
  ObjectiveTaskInput,
  ObjectiveTaskStatus,
} from "@/types/objectives";
import { AI_ASSISTED_FIELDS } from "./aiAssisted";

/** Spec 106: `world_events` code 44, a nudge to read the objectives again. */
export const OBJECTIVES_CHANGED_EVENT_CODE = 44;

const REVEAL_FIELDS = `id targetKind targetId toActorId toActorLabel createdAt`;
const LINK_FIELDS = `kind id title href`;

export const OBJECTIVE_FIELDS = `
  id
  worldId
  title
  body
  bodyHtml
  giver { ${LINK_FIELDS} }
  place { ${LINK_FIELDS} }
  status
  statusChangedAt
  tags
  position
  tasks {
    id
    objectiveId
    title
    body
    bodyHtml
    optional
    hidden
    status
    statusChangedAt
    position
    shownTo { ${REVEAL_FIELDS} }
    secret
    ${AI_ASSISTED_FIELDS}
  }
  shownTo { ${REVEAL_FIELDS} }
  ${AI_ASSISTED_FIELDS}
  secret
  rewards { ${PLANNED_REWARD_FIELDS} }
  grants { ${REWARD_GRANT_FIELDS} }
  createdAt
  updatedAt
`;

export interface ObjectiveFilter {
  status?: ObjectiveStatus | null;
  tag?: string | null;
  search?: string | null;
}

/** The objectives this reader may see, in the Game Master's order. */
export async function getWorldObjectives(
  worldId: string,
  filter: ObjectiveFilter = {},
): Promise<ObjectiveRecord[]> {
  const data = await postGraphQL<{ worldObjectives: ObjectiveRecord[] }>(
    `
      query WorldObjectives(
        $worldId: UUID!
        $status: ObjectiveStatus
        $tag: String
        $search: String
      ) {
        worldObjectives(
          worldId: $worldId
          status: $status
          tag: $tag
          search: $search
        ) { ${OBJECTIVE_FIELDS} }
      }
    `,
    {
      worldId,
      status: filter.status ?? null,
      tag: filter.tag ?? null,
      search: filter.search?.trim() || null,
    },
  );
  return data.worldObjectives;
}

/** One objective, or null when this reader may not see it. */
export async function getObjective(
  worldId: string,
  id: string,
): Promise<ObjectiveRecord | null> {
  const data = await postGraphQL<{ objective: ObjectiveRecord | null }>(
    `
      query Objective($worldId: UUID!, $id: UUID!) {
        objective(worldId: $worldId, id: $id) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { worldId, id },
  );
  return data.objective;
}

export async function getObjectiveTags(worldId: string): Promise<string[]> {
  const data = await postGraphQL<{ objectiveTags: string[] }>(
    `query ObjectiveTags($worldId: UUID!) { objectiveTags(worldId: $worldId) }`,
    { worldId },
  );
  return data.objectiveTags;
}

export async function createObjective(
  worldId: string,
  input: ObjectiveInput,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ createObjective: ObjectiveRecord }>(
    `
      mutation CreateObjective($worldId: UUID!, $input: ObjectiveInput!) {
        createObjective(worldId: $worldId, input: $input) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { worldId, input },
  );
  return data.createObjective;
}

export async function updateObjective(
  id: string,
  input: ObjectiveInput,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ updateObjective: ObjectiveRecord }>(
    `
      mutation UpdateObjective($id: UUID!, $input: ObjectiveInput!) {
        updateObjective(id: $id, input: $input) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { id, input },
  );
  return data.updateObjective;
}

export async function deleteObjective(id: string): Promise<boolean> {
  const data = await postGraphQL<{ deleteObjective: boolean }>(
    `mutation DeleteObjective($id: UUID!) { deleteObjective(id: $id) }`,
    { id },
  );
  return data.deleteObjective;
}

export async function reorderObjectives(
  worldId: string,
  ids: string[],
): Promise<ObjectiveRecord[]> {
  const data = await postGraphQL<{ reorderObjectives: ObjectiveRecord[] }>(
    `
      mutation ReorderObjectives($worldId: UUID!, $ids: [UUID!]!) {
        reorderObjectives(worldId: $worldId, ids: $ids) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { worldId, ids },
  );
  return data.reorderObjectives;
}

export async function addObjectiveTask(
  objectiveId: string,
  input: ObjectiveTaskInput,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ addObjectiveTask: ObjectiveRecord }>(
    `
      mutation AddObjectiveTask($objectiveId: UUID!, $input: ObjectiveTaskInput!) {
        addObjectiveTask(objectiveId: $objectiveId, input: $input) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { objectiveId, input },
  );
  return data.addObjectiveTask;
}

export async function updateObjectiveTask(
  taskId: string,
  input: ObjectiveTaskInput,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ updateObjectiveTask: ObjectiveRecord }>(
    `
      mutation UpdateObjectiveTask($taskId: UUID!, $input: ObjectiveTaskInput!) {
        updateObjectiveTask(taskId: $taskId, input: $input) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { taskId, input },
  );
  return data.updateObjectiveTask;
}

export async function deleteObjectiveTask(
  taskId: string,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ deleteObjectiveTask: ObjectiveRecord }>(
    `
      mutation DeleteObjectiveTask($taskId: UUID!) {
        deleteObjectiveTask(taskId: $taskId) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { taskId },
  );
  return data.deleteObjectiveTask;
}

export async function setObjectiveStatus(
  objectiveId: string,
  status: ObjectiveStatus,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ setObjectiveStatus: ObjectiveRecord }>(
    `
      mutation SetObjectiveStatus($objectiveId: UUID!, $status: ObjectiveStatus!) {
        setObjectiveStatus(objectiveId: $objectiveId, status: $status) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { objectiveId, status },
  );
  return data.setObjectiveStatus;
}

/** For a hidden sub-task, `show` says whether players then see it. */
export async function settleObjectiveTask(
  taskId: string,
  status: ObjectiveTaskStatus,
  show?: boolean,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ settleObjectiveTask: ObjectiveRecord }>(
    `
      mutation SettleObjectiveTask(
        $taskId: UUID!
        $status: ObjectiveTaskStatus!
        $show: Boolean
      ) {
        settleObjectiveTask(taskId: $taskId, status: $status, show: $show) {
          ${OBJECTIVE_FIELDS}
        }
      }
    `,
    { taskId, status, show: show ?? null },
  );
  return data.settleObjectiveTask;
}
