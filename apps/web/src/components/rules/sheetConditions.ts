import type { WorldSystemCondition } from "@/api/actorConditions";
import type { ActorSheetCondition } from "@/host";

/** A held condition as the world store's token carries it. */
export interface HeldTokenCondition {
  id: string;
  level?: number | null;
  /** The held conditions that imply it, by id. */
  implied?: string[];
}

/**
 * Spec 126 T034: what the host hands a system's sheet about the conditions
 * its character holds, named as the system names them. Read from the token
 * the world store already has; a sheet is never handed a way to fetch it.
 */
export function sheetConditions(
  held: readonly HeldTokenCondition[] | undefined,
  declared: readonly WorldSystemCondition[],
): ActorSheetCondition[] {
  const nameOf = (id: string) =>
    declared.find((condition) => condition.id === id)?.label ?? id;
  return (held ?? []).map((condition) => ({
    id: condition.id,
    name: nameOf(condition.id),
    level: condition.level ?? null,
    impliedBy: (condition.implied ?? []).map(nameOf),
  }));
}
