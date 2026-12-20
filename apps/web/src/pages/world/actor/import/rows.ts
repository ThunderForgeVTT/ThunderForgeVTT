/**
 * Spec 048: how the review names what a sheet will change. Plain functions,
 * so the rows stay thin and the wording is tested once.
 */
import type {
  ContentResolution,
  FieldCertainty,
  SheetContentChange,
  SheetFieldChange,
} from "@/api/sheetImport";

/** `ability_data.strength` reads as "strength"; the name as "Name". */
export function fieldLabel(field: SheetFieldChange): string {
  if (field.target === "actor.label") return "Name";
  const leaf = field.target.split(".").pop() ?? field.target;
  return leaf.replace(/_/g, " ");
}

/** A value as the review shows it. Absent reads as an em dash. */
export function shownValue(value: unknown): string {
  if (value === null || value === undefined || value === "") return "—";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") {
    return String(value);
  }
  if (Array.isArray(value)) {
    if (value.every((v) => typeof v !== "object" || v === null)) {
      return value.map(String).join(", ");
    }
    // A list of named things, a lineage of skills say, reads as its names.
    if (value.every(isNamed)) {
      return value
        .map((v) =>
          typeof v.level === "number" ? `${v.name} ${v.level}` : v.name,
        )
        .join(", ");
    }
    return JSON.stringify(value);
  }
  return JSON.stringify(value);
}

function isNamed(value: unknown): value is { name: string; level?: unknown } {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as { name?: unknown }).name === "string"
  );
}

export const CERTAINTY_TEXT: Record<FieldCertainty, string> = {
  READ: "read",
  UNCERTAIN: "check this",
  UNREAD: "not read",
  CORRECTED: "corrected",
};

export const RESOLUTION_TEXT: Record<ContentResolution, string> = {
  WORLD: "in the world",
  STAGED_EXISTING: "already awaiting the GM",
  STAGED_NEW: "new: awaits the GM",
  DIFFERS: "differs from the world's: awaits the GM",
};

export function contentText(change: SheetContentChange): string {
  return change.removed
    ? "no longer on the sheet: removed"
    : RESOLUTION_TEXT[change.resolution];
}

/** "long_rest" as "long rest". */
const words = (text: string) => text.replace(/_/g, " ");

/** "1 lb.", "0.075 lb.". */
const pounds = (weight: number) => `${Number(weight.toFixed(3))} lb.`;

/**
 * Spec 119 FR-051: what the sheet says about a piece, in plain words, after
 * its name: "×2, 1 lb. each", "2 / long rest · 1 Reaction",
 * "Choice: Protector", "Ritual · Concentration". Empty when it says nothing.
 */
export function contentDetails(change: SheetContentChange): string {
  const { link, fields } = change;
  const parts: string[] = [];
  if (link.choice) parts.push(`Choice: ${link.choice}`);
  const uses =
    link.uses !== null
      ? `${link.uses} / ${words(link.recharge ?? "use")}`
      : null;
  const activation =
    typeof fields.activation === "string" ? fields.activation : null;
  if (uses && activation) parts.push(`${uses} \u00b7 ${activation}`);
  else if (uses) parts.push(uses);
  else if (activation) parts.push(activation);
  if (change.kind === "item") {
    const weight = typeof fields.weight === "number" ? fields.weight : null;
    const quantity = link.quantity ?? 1;
    if (quantity !== 1 || weight !== null) {
      const each = weight !== null ? pounds(weight) : null;
      if (quantity !== 1)
        parts.push(
          each ? `\u00d7${quantity}, ${each} each` : `\u00d7${quantity}`,
        );
      else if (each) parts.push(each);
    }
    if (link.attuned) parts.push("attuned");
  }
  if (fields.ritual === true) parts.push("Ritual");
  if (fields.concentration === true) parts.push("Concentration");
  if (link.prepared === true) parts.push("prepared");
  // Spec 122 FR-022: what this character keeps as its own, beside the
  // shared piece: its attack numbers and its own printed text.
  const attack = link.attack ?? null;
  if (attack && typeof attack.to_hit === "number") {
    const hit = attack.to_hit >= 0 ? `+${attack.to_hit}` : `${attack.to_hit}`;
    const damage =
      typeof attack.damage === "string" ? `, ${attack.damage}` : "";
    parts.push(`Own attack: ${hit}${damage}`);
  } else if (attack && typeof attack.save_dc === "number") {
    parts.push(`Own save DC ${attack.save_dc}`);
  }
  if (link.details) parts.push("Own text kept");
  return parts.join(" \u00b7 ");
}

/** What accepting does to a field: nothing, a new value, or a replaced one. */
export type ChangeKind = "same" | "new" | "overwrites";

const isAbsent = (value: unknown) =>
  value === null || value === undefined || value === "";

export function changeKind(field: SheetFieldChange): ChangeKind {
  if (JSON.stringify(field.old) === JSON.stringify(field.new)) return "same";
  return isAbsent(field.old) ? "new" : "overwrites";
}

export const CHANGE_TEXT: Record<ChangeKind, string> = {
  same: "",
  new: "new",
  overwrites: "will overwrite",
};

export type FieldFilter = "all" | "uncertain" | "unread";

/** The review's filters: what to check, and what the reader could not read. */
export function filterFields(
  fields: SheetFieldChange[],
  filter: FieldFilter,
): SheetFieldChange[] {
  if (filter === "uncertain") {
    return fields.filter((f) => f.certainty === "UNCERTAIN");
  }
  if (filter === "unread") {
    return fields.filter((f) => f.certainty === "UNREAD");
  }
  return fields;
}

/** A field the person may correct: one the reader was not sure of. */
/**
 * Whether the review offers to correct a field. A list of records, a skill
 * lineage say, is not one value to retype: it is fixed on the sheet after.
 */
export function correctable(field: SheetFieldChange): boolean {
  const value = field.new ?? field.old;
  const records =
    Array.isArray(value) && value.some((v) => typeof v === "object" && v);
  return field.certainty !== "READ" && !records;
}

/**
 * The typed text as a correction, shaped like the value it replaces: a
 * number for a number, a list for a list, JSON for anything structured.
 * `undefined` when the text does not fit.
 */
export function parseCorrection(
  field: SheetFieldChange,
  text: string,
): unknown {
  const trimmed = text.trim();
  if (trimmed === "") return undefined;
  const like = field.new ?? field.old;
  if (typeof like === "number" || (like == null && /^-?\d+$/.test(trimmed))) {
    const number = Number(trimmed);
    return Number.isFinite(number) ? number : undefined;
  }
  if (Array.isArray(like) && like.every((v) => typeof v !== "object")) {
    return trimmed
      .split(",")
      .map((part) => part.trim())
      .filter(Boolean);
  }
  if (like !== null && typeof like === "object") {
    try {
      return JSON.parse(trimmed) as unknown;
    } catch {
      return undefined;
    }
  }
  return trimmed;
}

/** `trait_data.notes` reads as "notes". */
export function goesToText(goesTo: string): string {
  const leaf = goesTo.split(".").pop() ?? goesTo;
  return leaf.replace(/_/g, " ");
}

/**
 * What the review lists of the content (T073). On a re-import it is only
 * what changes: what is new, what differs from the world's, and what leaves
 * the sheet. Content linked already, and the same, is counted instead.
 */
export function contentToReview(
  content: SheetContentChange[],
  isReimport: boolean,
): { shown: SheetContentChange[]; unchanged: number } {
  if (!isReimport) return { shown: content, unchanged: 0 };
  const shown = content.filter(
    (change) =>
      change.removed || !change.linked || change.resolution === "DIFFERS",
  );
  return { shown, unchanged: content.length - shown.length };
}
