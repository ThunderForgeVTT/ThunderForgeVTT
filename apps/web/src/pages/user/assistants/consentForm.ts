import type {
  AssistantScope,
  AssistantWorldChoice,
  AssistantWorldGrant,
} from "@/types/assistants";

/**
 * Spec 107 T064: the consent form's rules, apart from the page that shows
 * them. The server checks all of it again; these rules only keep the
 * person from sending something it would refuse.
 */

/** What the person picked for one world: nothing, Game Master, or a character's id. */
export type WorldPick = "none" | "gm" | { actorId: string };

export interface PerspectiveOption {
  value: string;
  label: string;
}

export const NOT_IN_THIS_WORLD = "none";
export const AS_GAME_MASTER = "gm";

/** The choices one world offers, as the server offered them. */
export function perspectiveOptions(
  world: AssistantWorldChoice,
): PerspectiveOption[] {
  const options: PerspectiveOption[] = [
    { value: NOT_IN_THIS_WORLD, label: "Not this world" },
  ];
  if (world.gameMasterOffered) {
    options.push({ value: AS_GAME_MASTER, label: "As Game Master" });
  }
  for (const character of world.characters) {
    options.push({ value: character.id, label: `As ${character.label}` });
  }
  return options;
}

export function pickFromValue(value: string): WorldPick {
  if (value === NOT_IN_THIS_WORLD) return "none";
  if (value === AS_GAME_MASTER) return "gm";
  return { actorId: value };
}

export function valueOfPick(pick: WorldPick): string {
  if (pick === "none") return NOT_IN_THIS_WORLD;
  if (pick === "gm") return AS_GAME_MASTER;
  return pick.actorId;
}

export const WRITING_NOT_ALLOWED =
  "Its Game Master has not allowed assistants to write here.";

export function isWriteScope(scope: string): boolean {
  return scope.endsWith(":write");
}

/**
 * The note shown beside a chosen world where writing is asked for but not
 * allowed: the connection still reads there.
 */
export function writingNote(
  world: AssistantWorldChoice,
  pick: WorldPick,
  keptScopes: string[],
): string | null {
  if (pick === "none" || world.writingAllowed) return null;
  if (pick === "gm") return null;
  return keptScopes.some(isWriteScope) ? WRITING_NOT_ALLOWED : null;
}

/** The scopes as the page lists them: each with its words. */
export function scopeLines(scopes: AssistantScope[]): string[] {
  return scopes.map((scope) =>
    scope.explanation ? `${scope.explanation}` : scope.id,
  );
}

export interface ConsentCheck {
  grants: AssistantWorldGrant[];
  error: string | null;
}

/** The grants to send, or why there is nothing to send yet. */
export function checkConsent(
  worlds: AssistantWorldChoice[],
  picks: Record<string, WorldPick>,
  keptScopes: string[],
): ConsentCheck {
  const grants: AssistantWorldGrant[] = [];
  for (const world of worlds) {
    const pick = picks[world.worldId] ?? "none";
    if (pick === "none") continue;
    if (pick === "gm") {
      if (!world.gameMasterOffered) {
        return {
          grants: [],
          error: `You cannot connect as Game Master in ${world.name}.`,
        };
      }
      grants.push({ worldId: world.worldId, perspective: "GAME_MASTER" });
      continue;
    }
    if (!world.characters.some((c) => c.id === pick.actorId)) {
      return {
        grants: [],
        error: `That character is not offered in ${world.name}.`,
      };
    }
    grants.push({
      worldId: world.worldId,
      perspective: "CHARACTER",
      actorId: pick.actorId,
    });
  }
  if (grants.length === 0) {
    return { grants, error: "Choose at least one world." };
  }
  if (keptScopes.length === 0) {
    return { grants: [], error: "Keep at least one permission." };
  }
  return { grants, error: null };
}
