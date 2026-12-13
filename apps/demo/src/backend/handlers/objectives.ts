/**
 * Spec 106 in the demo: the Game Master's objectives, their steps and their
 * progress, kept in this browser. By the server's rules
 * (`graphql/objectives.rs`): a new objective is hidden until shown, a
 * player sees a hidden step only once it is shown, and only the Game Master
 * writes or settles anything.
 */
import { GraphQLError } from "graphql";
import { viewerIsGm } from "../actors";
import { EVENT, record } from "../events";
import { revealsOf, shownToPlayer } from "../reveals";
import { rewardsView, setObjectiveView } from "./rewards";
import { demoState, markChanged, type DemoState, type Row } from "../state";

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Handler = (args: Args) => unknown;

const ONLY_GM = "Only the Game Master writes and settles objectives";

export function objectives(state: DemoState): Row[] {
  return (state.objectives ??= []);
}

function nudge(): void {
  record(EVENT.objectives, { action: "changed" });
  markChanged();
}

function requireGm(state: DemoState): void {
  if (!viewerIsGm(state)) throw new GraphQLError(ONLY_GM);
}

function find(state: DemoState, id: string): Row {
  const objective = objectives(state).find((o) => o.id === id);
  if (!objective) throw new GraphQLError("Objective not found");
  return objective;
}

function findTask(state: DemoState, taskId: string): [Row, Row] {
  for (const objective of objectives(state)) {
    const task = (objective.tasks as Row[]).find((t) => t.id === taskId);
    if (task) return [objective, task];
  }
  throw new GraphQLError("Sub-task not found");
}

function sees(state: DemoState, objective: Row): boolean {
  return (
    viewerIsGm(state) ||
    shownToPlayer(state, "OBJECTIVE", objective.id as string)
  );
}

function seesTask(state: DemoState, task: Row): boolean {
  return (
    viewerIsGm(state) ||
    !task.hidden ||
    shownToPlayer(state, "OBJECTIVE_TASK", task.id as string)
  );
}

function link(state: DemoState, kind: string, id: unknown): Row | null {
  if (!id) return null;
  if (kind === "ACTOR") {
    const actor = state.actors.find((a) => a.id === id);
    if (!actor) return null;
    return {
      kind,
      id,
      title: actor.label,
      href: `/world/${state.world.id}/actor/${String(id)}/view`,
    };
  }
  if (kind === "LORE_ENTRY") {
    const entry = state.lore.find((e) => e.id === id);
    if (!entry || (!viewerIsGm(state) && entry.hidden)) return null;
    return {
      kind,
      id,
      title: entry.title,
      href: `/world/${state.world.id}/lore/${String(id)}/view`,
    };
  }
  const scene = state.scenes.find((s) => s.sceneId === id);
  if (!scene) return null;
  return {
    kind: "SCENE",
    id,
    title: scene.name,
    href: `/world/${state.world.id}/scenes/${String(id)}`,
  };
}

function secret(
  state: DemoState,
  kind: "OBJECTIVE" | "OBJECTIVE_TASK",
  id: string,
) {
  if (viewerIsGm(state)) return false;
  const mine = revealsOf(state, kind, id);
  return mine.length > 0 && !mine.some((r) => r.toActorId === null);
}

/** One objective as the viewer may read it. */
export function objectiveView(state: DemoState, objective: Row): Row {
  const gm = viewerIsGm(state);
  const tasks = (objective.tasks as Row[])
    .filter((t) => seesTask(state, t))
    .map((t) => ({
      ...t,
      objectiveId: objective.id,
      bodyHtml: t.body ? `<p>${escape(String(t.body))}</p>` : "",
      hidden: gm && Boolean(t.hidden),
      shownTo: gm ? revealsOf(state, "OBJECTIVE_TASK", t.id as string) : [],
      secret: secret(state, "OBJECTIVE_TASK", t.id as string),
    }));
  return {
    ...objective,
    worldId: state.world.id,
    bodyHtml: objective.body ? `<p>${escape(String(objective.body))}</p>` : "",
    giver: link(state, "ACTOR", objective.giverActorId),
    place: objective.placeLoreEntryId
      ? link(state, "LORE_ENTRY", objective.placeLoreEntryId)
      : link(state, "SCENE", objective.placeSceneId),
    tasks,
    shownTo: gm ? revealsOf(state, "OBJECTIVE", objective.id as string) : [],
    secret: secret(state, "OBJECTIVE", objective.id as string),
    ...rewardsView(
      state,
      objective,
      tasks.map((t) => (t as Row).id as string),
    ),
    plannedRewards: undefined,
    rewardGrants: undefined,
  };
}

setObjectiveView(objectiveView);

function escape(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

function tagsOf(raw: unknown): string[] {
  const out: string[] = [];
  for (const tag of (raw as string[] | null) ?? []) {
    const t = tag.trim().toLowerCase();
    if (t && !out.includes(t)) out.push(t);
  }
  return out;
}

function written(input: Args): Row {
  const title = String(input.title ?? "").trim();
  if (!title) throw new GraphQLError("An objective needs a title");
  if (input.placeLoreEntryId && input.placeSceneId) {
    throw new GraphQLError(
      "An objective has one place: a lore entry or a scene",
    );
  }
  return {
    title,
    body: input.body ?? "",
    giverActorId: input.giverActorId ?? null,
    placeLoreEntryId: input.placeLoreEntryId ?? null,
    placeSceneId: input.placeSceneId ?? null,
    tags: tagsOf(input.tags),
  };
}

function ordered(state: DemoState): Row[] {
  return [...objectives(state)].sort(
    (a, b) => Number(a.position) - Number(b.position),
  );
}

export const objectiveQueries: Record<string, Handler> = {
  worldObjectives: ({ status, tag, search }) => {
    const state = demoState();
    const words = String(search ?? "")
      .trim()
      .toLowerCase();
    const wanted = tag ? String(tag).trim().toLowerCase() : null;
    return ordered(state)
      .filter((o) => sees(state, o))
      .filter((o) => !status || o.status === status)
      .filter((o) => !wanted || (o.tags as string[]).includes(wanted))
      .filter(
        (o) =>
          !words ||
          `${String(o.title)} ${String(o.body)}`.toLowerCase().includes(words),
      )
      .map((o) => objectiveView(state, o));
  },
  objective: ({ id }) => {
    const state = demoState();
    const objective = objectives(state).find((o) => o.id === id);
    return objective && sees(state, objective)
      ? objectiveView(state, objective)
      : null;
  },
  objectiveTags: () => {
    const state = demoState();
    const tags = new Set<string>();
    for (const o of objectives(state).filter((x) => sees(state, x))) {
      for (const t of o.tags as string[]) tags.add(t);
    }
    return [...tags].sort();
  },
};

export const objectiveMutations: Record<string, Handler> = {
  createObjective: ({ input }) => {
    const state = demoState();
    requireGm(state);
    const at = new Date().toISOString();
    const objective: Row = {
      id: crypto.randomUUID(),
      ...written(input),
      status: "ACTIVE",
      statusChangedAt: null,
      position: objectives(state).length,
      tasks: [],
      createdAt: at,
      updatedAt: at,
    };
    objectives(state).push(objective);
    nudge();
    return objectiveView(state, objective);
  },
  updateObjective: ({ id, input }) => {
    const state = demoState();
    requireGm(state);
    const objective = find(state, id);
    Object.assign(objective, written(input), {
      updatedAt: new Date().toISOString(),
    });
    nudge();
    return objectiveView(state, objective);
  },
  deleteObjective: ({ id }) => {
    const state = demoState();
    requireGm(state);
    const list = objectives(state);
    const at = list.findIndex((o) => o.id === id);
    if (at < 0) return false;
    list.splice(at, 1);
    nudge();
    return true;
  },
  reorderObjectives: ({ ids }) => {
    const state = demoState();
    requireGm(state);
    const rest = ordered(state).filter(
      (o) => !(ids as string[]).includes(o.id as string),
    );
    const first = (ids as string[]).map((id) => find(state, id));
    [...first, ...rest].forEach((o, i) => (o.position = i));
    nudge();
    return ordered(state).map((o) => objectiveView(state, o));
  },
  addObjectiveTask: ({ objectiveId, input }) => {
    const state = demoState();
    requireGm(state);
    const objective = find(state, objectiveId);
    const title = String(input.title ?? "").trim();
    if (!title) throw new GraphQLError("A sub-task needs a title");
    const tasks = objective.tasks as Row[];
    tasks.push({
      id: crypto.randomUUID(),
      title,
      body: input.body ?? "",
      optional: Boolean(input.optional),
      hidden: Boolean(input.hidden),
      status: "OPEN",
      statusChangedAt: null,
      position: tasks.length,
    });
    nudge();
    return objectiveView(state, objective);
  },
  updateObjectiveTask: ({ taskId, input }) => {
    const state = demoState();
    requireGm(state);
    const [objective, task] = findTask(state, taskId);
    const title = String(input.title ?? "").trim();
    if (!title) throw new GraphQLError("A sub-task needs a title");
    Object.assign(task, {
      title,
      body: input.body ?? "",
      optional: Boolean(input.optional),
      hidden: Boolean(input.hidden),
    });
    nudge();
    return objectiveView(state, objective);
  },
  deleteObjectiveTask: ({ taskId }) => {
    const state = demoState();
    requireGm(state);
    const [objective, task] = findTask(state, taskId);
    objective.tasks = (objective.tasks as Row[]).filter((t) => t !== task);
    nudge();
    return objectiveView(state, objective);
  },
  reorderObjectiveTasks: ({ objectiveId, ids }) => {
    const state = demoState();
    requireGm(state);
    const objective = find(state, objectiveId);
    const tasks = objective.tasks as Row[];
    const first = (ids as string[]).map((id) => {
      const t = tasks.find((x) => x.id === id);
      if (!t) throw new GraphQLError("Sub-task not found");
      return t;
    });
    objective.tasks = [...first, ...tasks.filter((t) => !first.includes(t))];
    (objective.tasks as Row[]).forEach((t, i) => (t.position = i));
    nudge();
    return objectiveView(state, objective);
  },
  setObjectiveStatus: ({ objectiveId, status }) => {
    const state = demoState();
    requireGm(state);
    const objective = find(state, objectiveId);
    if (objective.status !== status) {
      objective.status = status;
      objective.statusChangedAt = new Date().toISOString();
      nudge();
    }
    return objectiveView(state, objective);
  },
  settleObjectiveTask: ({ taskId, status, show }) => {
    const state = demoState();
    requireGm(state);
    const [objective, task] = findTask(state, taskId);
    const reveal = show ?? status === "CLEARED";
    if (task.hidden && status !== "OPEN" && reveal) {
      const list = (state.reveals ??= []);
      if (
        !list.some(
          (r) =>
            r.targetKind === "OBJECTIVE_TASK" &&
            r.targetId === taskId &&
            r.toActorId === null,
        )
      ) {
        list.push({
          id: crypto.randomUUID(),
          targetKind: "OBJECTIVE_TASK",
          targetId: taskId,
          toActorId: null,
          createdAt: new Date().toISOString(),
        });
      }
    }
    task.status = status;
    task.statusChangedAt = new Date().toISOString();
    nudge();
    return objectiveView(state, objective);
  },
};
