import type { WorldEventLike } from "@/engine/world/sync";

/** Spec 107: `EVENT_CODE_ASSISTANT_WROTE` on the server. */
export const ASSISTANT_WROTE = 45;

/** What an assistant wrote, as kinds the server names them. */
export type AssistantWriteKind =
  | "lore_entry"
  | "actor"
  | "item"
  | "ability"
  | "collection_entry"
  | "objective"
  | "objective_task";

/**
 * The kind an assistant-write event names, or null for any other event.
 * The payload (`{kind, contentId, client}`) may arrive as an object or as
 * its JSON text.
 */
export function assistantWriteKind(event: WorldEventLike): string | null {
  const code = event.eventCode ?? event.event_code;
  if (code !== ASSISTANT_WROTE) return null;
  let payload = event.tokenEvent ?? event.token_event;
  if (typeof payload === "string") {
    try {
      payload = JSON.parse(payload) as unknown;
    } catch {
      return null;
    }
  }
  if (payload && typeof payload === "object" && "kind" in payload) {
    const kind = (payload as { kind: unknown }).kind;
    return typeof kind === "string" ? kind : null;
  }
  return null;
}
