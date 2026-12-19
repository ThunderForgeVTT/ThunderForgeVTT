/**
 * Spec 120: what the character page offers whom, in one place. The answer
 * is derived from the server's `myPermissionLevel` (and whether the caller
 * runs the table); every write behind these offers is checked again on the
 * server, so this only decides what is drawn.
 */
import type { WorldActorRecord } from "@/types/actor";
import { mayEditActor } from "./actorEditRight";

export type CharacterMode = "view" | "edit";

export interface CharacterPageOffers {
  /** The View | Edit control. */
  modeSwitch: boolean;
  /** The character's own fields are inputs. */
  editable: boolean;
  /** The Sheet panel (Upload sheet, D&D Beyond); it gates itself further. */
  sheetPanel: boolean;
  /** The Game Master's table switches. */
  gmPanel: boolean;
  /** Deleting the character, from view mode. */
  delete: boolean;
}

export function characterPageOffers({
  mode,
  permission,
  isGm,
}: {
  mode: CharacterMode;
  permission: WorldActorRecord["myPermissionLevel"];
  isGm: boolean;
}): CharacterPageOffers {
  const mayEdit = mayEditActor({ myPermissionLevel: permission });
  const editable = mayEdit && mode === "edit";
  return {
    modeSwitch: mayEdit,
    editable,
    sheetPanel: editable,
    gmPanel: isGm,
    delete: isGm && mode === "view",
  };
}

/** The page's address in a mode, keeping where it was opened from. */
export function characterPath(
  worldId: string,
  actorId: string,
  mode: CharacterMode,
  fromPlayers: boolean,
): string {
  return `/world/${worldId}/actor/${actorId}/${mode}${
    fromPlayers ? "?from=players" : ""
  }`;
}
