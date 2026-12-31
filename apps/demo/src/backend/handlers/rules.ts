/**
 * Spec 126's rules coverage, counted from what the demo world really holds:
 * the system's conditions and the attacks its creatures have. Nobody has
 * marked an entry and no book is switched on, so nothing else counts.
 */
import system from "../../../../../packs/systems/dnd5e/system.json";
import { viewerIsGm } from "../actors";
import { demoState, type Row } from "../state";
import { actorAbilities } from "./combatAbilities";
import { refuse, type Handler } from "./common";

type Status = "runs" | "partly" | "ruling";

interface ConditionEffects {
  rolls?: unknown[];
  restrict?: unknown[];
  speed?: unknown;
  implies?: unknown[];
  damage?: unknown;
  ruling?: unknown[];
}

/** `condition_status` (`thunderforge-rules/src/status.rs`). */
function conditionStatus(effects?: ConditionEffects | null): Status {
  const expressed =
    !!effects?.rolls?.length ||
    !!effects?.restrict?.length ||
    effects?.speed != null ||
    !!effects?.implies?.length ||
    effects?.damage != null;
  if (!expressed) return "ruling";
  return effects?.ruling?.length ? "partly" : "runs";
}

function countOf(kind: string, statuses: Status[]): Row {
  const n = (status: Status) => statuses.filter((s) => s === status).length;
  return {
    kind,
    runs: n("runs"),
    partly: n("partly"),
    ruling: n("ruling"),
    markedByGm: 0,
    total: statuses.length,
  };
}

/** `world_coverage_pg` (`rules/coverage.rs`). */
const worldRulesCoverage: Handler = () => {
  const state = demoState();
  if (!viewerIsGm(state)) refuse("Only a Game Master sees the rules coverage");
  // The demo's attacks are formulas with no rules block, which the server
  // reads as needing a ruling.
  const attacks = state.actors
    .filter((actor) => actor.isNpc)
    .flatMap((actor) => actorAbilities(state, actor.id as string))
    .map((): Status => "ruling");
  const conditions = (
    system.conditions as Array<{ effects?: ConditionEffects }>
  ).map((c) => conditionStatus(c.effects));
  return {
    kinds: [
      countOf("monster_ability", attacks),
      countOf("condition", conditions),
    ].filter((k) => (k.total as number) > 0),
    missing: [],
  };
};

export const rulesQueries: Record<string, Handler> = {
  worldRulesCoverage,
  // Spec 126's staging: no player has brought anything into the demo world.
  stagedContent: () => [],
};
