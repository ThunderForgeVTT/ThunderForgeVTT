import { postGraphQL } from "@/api/graphqlClient";

/** Spec 106 US5: one step of an objective's life, as this reader may read it. */
export type ObjectiveLogAction =
  | "WRITTEN"
  | "SHOWN"
  | "WITHDRAWN"
  | "TASK_CLEARED"
  | "TASK_FAILED"
  | "TASK_REOPENED"
  | "COMPLETED"
  | "FAILED"
  | "REOPENED"
  | "GRANTED"
  | "REVOKED"
  | "DELETED";

export interface ObjectiveLogEntry {
  id: string;
  action: ObjectiveLogAction;
  objectiveId: string | null;
  objectiveTitle: string | null;
  taskId: string | null;
  taskTitle: string | null;
  grantId: string | null;
  detail: string | null;
  actorIds: string[];
  toParty: boolean;
  byName: string;
  createdAt: string;
}

export interface ObjectiveLogFilter {
  objectiveId?: string | null;
  actorId?: string | null;
  before?: string | null;
  after?: string | null;
  limit?: number;
}

export async function getObjectiveLog(
  worldId: string,
  filter: ObjectiveLogFilter = {},
): Promise<{ entries: ObjectiveLogEntry[]; nextBefore: string | null }> {
  const data = await postGraphQL<{
    objectiveLog: { entries: ObjectiveLogEntry[]; nextBefore: string | null };
  }>(
    `
      query ObjectiveLog(
        $worldId: UUID!
        $objectiveId: UUID
        $actorId: UUID
        $before: DateTime
        $after: DateTime
        $limit: Int
      ) {
        objectiveLog(
          worldId: $worldId
          objectiveId: $objectiveId
          actorId: $actorId
          before: $before
          after: $after
          limit: $limit
        ) {
          entries {
            id action objectiveId objectiveTitle taskId taskTitle grantId
            detail actorIds toParty byName createdAt
          }
          nextBefore
        }
      }
    `,
    {
      worldId,
      objectiveId: filter.objectiveId ?? null,
      actorId: filter.actorId ?? null,
      before: filter.before ?? null,
      after: filter.after ?? null,
      limit: filter.limit ?? null,
    },
  );
  return data.objectiveLog;
}

const VERBS: Record<ObjectiveLogAction, string> = {
  WRITTEN: "wrote",
  SHOWN: "showed",
  WITHDRAWN: "withdrew",
  TASK_CLEARED: "cleared",
  TASK_FAILED: "failed",
  TASK_REOPENED: "reopened",
  COMPLETED: "completed",
  FAILED: "failed",
  REOPENED: "reopened",
  GRANTED: "granted",
  REVOKED: "took back",
  DELETED: "deleted",
};

/** "Mara cleared Find the relic — Clear the chapel". */
export function describeLogEntry(e: ObjectiveLogEntry): string {
  const what = e.objectiveTitle ?? "an objective";
  const subject =
    e.action === "GRANTED" || e.action === "REVOKED"
      ? `${e.detail ?? "a reward"} for ${what}`
      : e.taskTitle
        ? `${e.taskTitle} — ${what}`
        : what;
  return `${e.byName} ${VERBS[e.action]} ${subject}`;
}
