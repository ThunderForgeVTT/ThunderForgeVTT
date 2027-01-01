/**
 * Spec 132: where an actor belongs, its home town and faction, as a lore
 * entry or as plain words. An entry the viewer may not read is as if none
 * were set.
 */
import { actorVisible, findActor, viewerIsGm, visibleActors } from "../actors";
import { EVENT, now, record } from "../events";
import { demoState, markChanged, type DemoState, type Row } from "../state";
import { refuse, type Handler } from "./common";
import { visibleLore } from "./lore";

type Kind = "HOME" | "FACTION";
const LORE_KIND: Record<Kind, string> = {
  HOME: "location",
  FACTION: "faction",
};
const KINDS = Object.keys(LORE_KIND) as Kind[];
const MAX_TEXT = 120;

/** What an actor's row keeps: an entry, else words. */
type Kept = { loreEntryId?: string; text?: string };
const keptOf = (actor: Row, kind: Kind): Kept | undefined =>
  (actor.belongs as Partial<Record<Kind, Kept>> | undefined)?.[kind];

export function affiliationOf(
  state: DemoState,
  actor: Row,
  kind: Kind,
): Row | null {
  const kept = keptOf(actor, kind);
  if (!kept) return null;
  if (!kept.loreEntryId) {
    return { text: kept.text, loreEntryId: null, loreSlug: null };
  }
  const entry = visibleLore(state).find((e) => e.id === kept.loreEntryId);
  return entry
    ? { text: entry.title, loreEntryId: entry.id, loreSlug: entry.slug }
    : null;
}

export const affiliationQueries: Record<string, Handler> = {
  actorsOfLoreEntry: ({ loreEntryId }) => {
    const state = demoState();
    if (!visibleLore(state).some((entry) => entry.id === loreEntryId))
      return [];
    return visibleActors(state)
      .flatMap((actor) =>
        KINDS.filter(
          (kind) => keptOf(actor, kind)?.loreEntryId === loreEntryId,
        ).map((kind) => ({
          actorId: actor.id,
          label: actor.label,
          isNpc: actor.isNpc,
          kind,
        })),
      )
      .sort((a, b) => String(a.label).localeCompare(String(b.label)));
  },
};

export const affiliationMutations: Record<string, Handler> = {
  setActorsAffiliation: ({ input }) => {
    const state = demoState();
    const ids = [...new Set(input.actorIds as string[])];
    if (ids.length < 1 || ids.length > 200) refuse("Choose 1 to 200 actors");
    const actors = ids.map((id) => findActor(state, id));
    if (
      !viewerIsGm(state) &&
      actors.some((actor) => actor.isNpc || actor.id !== state.claimedActorId)
    ) {
      refuse(
        "You can set the home town and faction of the character you play, no other",
      );
    }
    const kind = input.kind as Kind;
    const text = String(input.text ?? "")
      .trim()
      .replace(/\s+/g, " ");
    const loreEntryId = (input.loreEntryId ?? null) as string | null;
    if (loreEntryId && text) {
      refuse("Give a lore entry or a text, not both");
    }
    if ([...text].length > MAX_TEXT) refuse("Use 120 characters or fewer");
    if (
      loreEntryId &&
      !visibleLore(state).some(
        (entry) => entry.id === loreEntryId && entry.kind === LORE_KIND[kind],
      )
    ) {
      refuse("Choose a place or faction from this world's lore");
    }
    const kept: Kept | undefined = loreEntryId
      ? { loreEntryId }
      : text
        ? { text }
        : undefined;
    for (const actor of actors) {
      actor.belongs = { ...(actor.belongs as Row | undefined), [kind]: kept };
      actor.updatedAt = now();
    }
    markChanged();
    for (const actor of actors.filter((a) => actorVisible(state, a))) {
      record(EVENT.actorSheet, { action: "changed", actorId: actor.id });
    }
    return ids;
  },
};
