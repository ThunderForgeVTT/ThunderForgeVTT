import type {
  ActorAffiliation,
  AffiliationKind,
  AffiliationValue,
} from "@/api/actorsGallery";

/** What the pages call each kind, and the lore kind it may link to. */
export const AFFILIATION: Record<
  AffiliationKind,
  { label: string; lower: string; thing: string; loreKind: string }
> = {
  HOME: {
    label: "Home town",
    lower: "home town",
    thing: "place",
    loreKind: "location",
  },
  FACTION: {
    label: "Faction",
    lower: "faction",
    thing: "faction",
    loreKind: "faction",
  },
};

/** The server's own limit. */
export const AFFILIATION_MAX = 120;

/** What stands in the field: a text, and the entry it was matched to. */
export interface AffiliationDraft {
  text: string;
  loreEntryId: string | null;
}

export const draftOf = (now: ActorAffiliation | null): AffiliationDraft => ({
  text: now?.text ?? "",
  loreEntryId: now?.loreEntryId ?? null,
});

/** What the draft asks the server to keep; an empty field clears it. */
export function valueOf(draft: AffiliationDraft): AffiliationValue {
  if (draft.loreEntryId) return { loreEntryId: draft.loreEntryId };
  const text = draft.text.trim();
  return text ? { text } : null;
}

/** Whether saving the draft would change anything. */
export function isChanged(
  draft: AffiliationDraft,
  now: ActorAffiliation | null,
): boolean {
  if (draft.loreEntryId || now?.loreEntryId) {
    return draft.loreEntryId !== (now?.loreEntryId ?? null);
  }
  return draft.text.trim() !== (now?.text ?? "");
}

export interface LoreTitle {
  id: string;
  title: string;
}

const fold = (text: string) => text.trim().toLocaleLowerCase();

/**
 * What typing `text` means: the one entry with exactly that title, else the
 * text itself. Two entries of one title are told apart by choosing.
 */
export function draftFor(
  text: string,
  entries: readonly LoreTitle[],
): AffiliationDraft {
  const same = entries.filter((entry) => fold(entry.title) === fold(text));
  return { text, loreEntryId: same.length === 1 ? same[0].id : null };
}

const SUGGESTIONS = 8;

/** The entries to offer: those that start with the text, then the rest. */
export function suggestionsFor(
  text: string,
  entries: readonly LoreTitle[],
): LoreTitle[] {
  const wanted = fold(text);
  const starts = entries.filter((entry) =>
    fold(entry.title).startsWith(wanted),
  );
  const holds = entries.filter(
    (entry) => !starts.includes(entry) && fold(entry.title).includes(wanted),
  );
  return [...starts, ...holds].slice(0, SUGGESTIONS);
}

/** The selection bar's button for a kind; focus returns there after its dialog. */
export const setButtonId = (kind: AffiliationKind) =>
  `actors-set-${kind === "HOME" ? "home" : "faction"}`;
