import type { RevealRecord } from "@/types/reveals";
import type { PlannedRewardRecord, RewardGrantRecord } from "@/types/rewards";
import type { AiAssistedTagData } from "@thunderforge/ui/ai-assisted-label.ts";

/** Spec 106: an objective's state, as the Game Master settles it. */
export type ObjectiveStatus = "ACTIVE" | "COMPLETED" | "FAILED";
export type ObjectiveTaskStatus = "OPEN" | "CLEARED" | "FAILED";

/** A giver or a place: something the reader may see, with its page. */
export interface ObjectiveLink {
  kind: string;
  id: string;
  title: string;
  href: string;
}

export interface ObjectiveTaskRecord {
  /** Spec 107. */
  aiAssisted?: AiAssistedTagData | null;
  id: string;
  objectiveId: string;
  title: string;
  body: string;
  bodyHtml: string;
  optional: boolean;
  /** Only ever true for whoever runs the world. */
  hidden: boolean;
  status: ObjectiveTaskStatus;
  statusChangedAt: string | null;
  position: number;
  shownTo: RevealRecord[];
  /** Shown to the reader's character alone. */
  secret: boolean;
}

export interface ObjectiveRecord {
  /** Spec 107. */
  aiAssisted?: AiAssistedTagData | null;
  id: string;
  worldId: string;
  title: string;
  body: string;
  bodyHtml: string;
  giver: ObjectiveLink | null;
  place: ObjectiveLink | null;
  status: ObjectiveStatus;
  statusChangedAt: string | null;
  tags: string[];
  position: number;
  tasks: ObjectiveTaskRecord[];
  shownTo: RevealRecord[];
  secret: boolean;
  /** The Game Master: all. A player: known and not yet granted. */
  rewards: PlannedRewardRecord[];
  /** The Game Master: all. A player: those their characters received. */
  grants: RewardGrantRecord[];
  createdAt: string;
  updatedAt: string;
}

export interface ObjectiveInput {
  title: string;
  body?: string;
  giverActorId?: string | null;
  placeLoreEntryId?: string | null;
  placeSceneId?: string | null;
  tags?: string[];
}

export interface ObjectiveTaskInput {
  title: string;
  body?: string;
  optional?: boolean;
  hidden?: boolean;
}

/** Spec 106 FR-012: how far along an objective is, from its sub-tasks. */
export function objectiveProgress(objective: ObjectiveRecord): {
  done: number;
  required: number;
} {
  const required = objective.tasks.filter((t) => !t.optional);
  return {
    done: required.filter((t) => t.status === "CLEARED").length,
    required: required.length,
  };
}
