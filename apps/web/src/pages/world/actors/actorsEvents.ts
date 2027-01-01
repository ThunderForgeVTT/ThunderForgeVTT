import type { WorldEventLike } from "@/engine/world/sync";
import { ACTOR_ACCESS_CHANGED_EVENT_CODE } from "@/engine/world/sync/actorAccess";
import { COMBAT_CHANGED_EVENT_CODE } from "@/engine/world/sync/playPanels";
import { ACTOR_SHEET_CHANGED_EVENT_CODE } from "@/engine/world/sync/tokenVision";
import { LORE_CHANGED_EVENT_CODE } from "@/pages/world/lore/useLoreChanged";
import { assistantWriteKind } from "@/pages/world/assistantWrites";

const CODES: readonly (number | undefined)[] = [
  // Its sheet, name or kind changed.
  ACTOR_SHEET_CHANGED_EVENT_CODE,
  // Names and who may see them changed: visibility travels with this one.
  COMBAT_CHANGED_EVENT_CODE,
  // It was claimed, freed or offered.
  ACTOR_ACCESS_CHANGED_EVENT_CODE,
  // The entry that is its home town or faction was renamed, hidden or deleted.
  LORE_CHANGED_EVENT_CODE,
];

/** Whether the gallery may read differently after this event. */
export function changesActors(event: WorldEventLike): boolean {
  return (
    CODES.includes(event.event_code ?? event.eventCode) ||
    assistantWriteKind(event) === "actor"
  );
}
